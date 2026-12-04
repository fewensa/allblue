use super::*;
use crate::{
    discovery::{interfaces::Interface, provider::Scan},
    NetDiscoveryConfig,
};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    ptr,
};

use std::cell::UnsafeCell;

type Ref = *mut c_void;
type BrowseReply = unsafe extern "C" fn(
    Ref,
    u32,
    u32,
    i32,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
);
type ResolveReply = unsafe extern "C" fn(
    Ref,
    u32,
    u32,
    i32,
    *const c_char,
    *const c_char,
    u16,
    u16,
    *const u8,
    *mut c_void,
);

// iOS libSystem re-exports libsystem_dnssd.
#[link(name = "System")]
unsafe extern "C" {
    fn DNSServiceBrowse(
        out: *mut Ref,
        flags: u32,
        index: u32,
        regtype: *const c_char,
        domain: *const c_char,
        cb: BrowseReply,
        ctx: *mut c_void,
    ) -> i32;
    fn DNSServiceResolve(
        out: *mut Ref,
        flags: u32,
        index: u32,
        name: *const c_char,
        regtype: *const c_char,
        domain: *const c_char,
        cb: ResolveReply,
        ctx: *mut c_void,
    ) -> i32;
    fn DNSServiceRefSockFD(reference: Ref) -> i32;
    fn DNSServiceProcessResult(reference: Ref) -> i32;
    fn DNSServiceRefDeallocate(reference: Ref);
}

struct SystemQuery {
    reference: Ref,
    events: Box<UnsafeCell<Vec<Event>>>,
}
// SAFETY: DNSServiceRef has no dispatch queue. One owning worker calls ProcessResult
// and disposes it; DNS-SD invokes callbacks synchronously only during ProcessResult.
unsafe impl Send for SystemQuery {}

impl Drop for SystemQuery {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of the successfully initialized service ref.
        unsafe { DNSServiceRefDeallocate(self.reference) };
    }
}

impl SystemQuery {
    fn new(start: impl FnOnce(*mut Ref, *mut c_void) -> i32) -> io::Result<Self> {
        let mut reference = ptr::null_mut();
        let events = Box::new(UnsafeCell::new(Vec::new()));
        let status = start(&mut reference, events.get().cast());
        if status != 0 {
            return Err(dns_error(status));
        }
        Ok(Self { reference, events })
    }
    fn resolve(key: &Instance) -> io::Result<Self> {
        let name = CString::new(key.name.as_str())?;
        let kind = CString::new(key.regtype.as_str())?;
        let domain = CString::new(key.domain.as_str())?;
        Self::new(|out, ctx| {
            // SAFETY: DNS-SD consumes the strings during Resolve and borrows our boxed context.
            unsafe {
                DNSServiceResolve(
                    out,
                    0,
                    key.interface,
                    name.as_ptr(),
                    kind.as_ptr(),
                    domain.as_ptr(),
                    resolved,
                    ctx,
                )
            }
        })
    }
}

impl Query for SystemQuery {
    fn events(&mut self) -> io::Result<Vec<Event>> {
        // SAFETY: self owns the live ref and service socket. Poll with a zero timeout.
        let fd = unsafe { DNSServiceRefSockFD(self.reference) };
        if fd < 0 {
            return Err(io::Error::other("Bonjour service socket unavailable"));
        }
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll references one initialized record exclusively for this call.
        let ready = unsafe { libc::poll(&mut poll, 1, 0) };
        if ready < 0 {
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        } else if ready > 0 {
            // SAFETY: only this thread pumps the service ref; callbacks append to our context.
            let status = unsafe { DNSServiceProcessResult(self.reference) };
            if status != 0 {
                return Err(dns_error(status));
            }
        }
        Ok(std::mem::take(self.events.get_mut()))
    }
}

// SAFETY: DNS-SD provides live NUL-terminated strings for successful callbacks.
unsafe fn string(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: caller ensures the DNS-SD string is live through this conversion.
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .ok()
        .map(str::to_owned)
}

unsafe extern "C" fn sighting(
    _: Ref,
    flags: u32,
    interface: u32,
    error: i32,
    name: *const c_char,
    regtype: *const c_char,
    domain: *const c_char,
    ctx: *mut c_void,
) {
    // SAFETY: this exact boxed context is retained until DNSServiceRefDeallocate.
    let events = unsafe { &mut *ctx.cast::<Vec<Event>>() };
    if error != 0 {
        events.push(Event::Failed(error));
        return;
    }
    // SAFETY: each string is borrowed from the successful browse callback.
    let labels = unsafe { (string(name), string(regtype), string(domain)) };
    if let (Some(name), Some(regtype), Some(domain)) = labels {
        events.push(Event::Seen(
            Instance {
                interface,
                name,
                regtype,
                domain,
            },
            flags & 2 != 0,
        ));
    }
}

unsafe extern "C" fn resolved(
    _: Ref,
    _: u32,
    _: u32,
    error: i32,
    _: *const c_char,
    host: *const c_char,
    port: u16,
    len: u16,
    txt: *const u8,
    ctx: *mut c_void,
) {
    // SAFETY: the owner retains the boxed context throughout ProcessResult.
    let events = unsafe { &mut *ctx.cast::<Vec<Event>>() };
    if error != 0 {
        events.push(Event::Failed(error));
        return;
    }
    // SAFETY: DNS-SD supplies a terminated hostname and exactly len record bytes.
    let Some(host) = (unsafe { string(host) }) else {
        return;
    };
    let bytes = if len == 0 {
        &[][..]
    } else if txt.is_null() {
        return;
    } else {
        // SAFETY: successful callback supplies the stated record length.
        unsafe { std::slice::from_raw_parts(txt, usize::from(len)) }
    };
    if let Some(txt) = super::super::txt::parse(bytes) {
        events.push(Event::Resolved(Resolved {
            host,
            port: u16::from_be(port),
            txt,
        }));
    }
}

pub(in crate::discovery) struct Browser(Browse<SystemQuery>);
pub(in crate::discovery) fn prepare(
    cfg: &NetDiscoveryConfig,
    links: &[Interface],
) -> io::Result<Vec<Browser>> {
    let mut browsers = Vec::new();
    if cfg.mdns_service_types.is_empty() {
        return Ok(browsers);
    }
    if cfg
        .bind
        .as_ref()
        .is_some_and(|b| b.android_network_handle.is_some())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Android network handle on iOS",
        ));
    }
    if cfg.mdns_destination.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "System Bonjour selects its own DNS destination",
        ));
    }
    let indices = if cfg.bind.is_some() {
        links
            .iter()
            .filter_map(|link| link.binding.interface_index.filter(|index| *index != 0))
            .collect::<std::collections::BTreeSet<_>>()
    } else {
        [0].into()
    };
    if indices.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Selected interface has no Bonjour index",
        ));
    }
    for service in &cfg.mdns_service_types {
        let bare = service.trim_end_matches('.').trim_end_matches(".local");
        let protocol = if bare.ends_with("._tcp") {
            NetProtocol::Tcp
        } else if bare.ends_with("._udp") {
            NetProtocol::Udp
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "DNS-SD service requires a transport label",
            ));
        };
        let regtype = CString::new(bare)?;
        for &idx in &indices {
            let query = SystemQuery::new(|out, ctx| {
                // SAFETY: output slot and boxed callback context are valid; strings are copied by Browse.
                unsafe {
                    DNSServiceBrowse(
                        out,
                        0,
                        idx,
                        regtype.as_ptr(),
                        c"local.".as_ptr(),
                        sighting,
                        ctx,
                    )
                }
            })?;
            browsers.push(Browser(Browse {
                query,
                pending: BTreeMap::new(),
                service: service.clone(),
                protocol,
            }));
        }
    }
    Ok(browsers)
}

impl Browser {
    pub(in crate::discovery) fn step(&mut self, scan: &Scan) -> io::Result<()> {
        self.0.step(Instant::now(), SystemQuery::resolve, |detail| {
            scan.emit(detail)
        })
    }
}
