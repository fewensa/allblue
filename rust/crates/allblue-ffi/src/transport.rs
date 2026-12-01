use crate::abi::*;
use crate::boundary::{invalid, output, status, versioned};
use crate::channel::ChannelHandle;
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, Result, Transport,
};
use std::sync::Arc;

fn unsupported() -> Error {
    Error::new(ErrorCode::Unsupported, "Transport backend unavailable")
}

pub(crate) fn selector(value: i32) -> Result<Transport> {
    match value {
        0 => Ok(Transport::All),
        1 => Ok(Transport::Ble),
        2 => Ok(Transport::Classic),
        3 => Ok(Transport::Usb),
        4 => Ok(Transport::Serial),
        _ => Err(invalid("Unknown transport")),
    }
}

type Snapshot = fn() -> Result<Vec<ALLBlueDevice>>;
type Start = fn(Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>;
struct Hooks {
    snapshot: Snapshot,
    start: Start,
}
macro_rules! backend {
    ($module:ident, $feature:literal, $opts:ty) => {
        #[cfg(feature = $feature)]
        mod $module {
            use super::*;
            pub(super) const HOOKS: Hooks = Hooks {
                snapshot: || Err(unsupported()),
                start: |_| Err(unsupported()),
            };
            pub(super) fn open(_opts: $opts) -> Result<ChannelHandle> {
                Err(unsupported())
            }
        }
    };
}
backend!(ble, "ble", allblue_ble_open_opts_t);
backend!(classic, "classic", allblue_classic_open_opts_t);
backend!(usb, "usb", allblue_usb_open_opts_t);
backend!(serial, "serial", allblue_serial_open_opts_t);
fn hooks(transport: Transport) -> Result<Hooks> {
    match transport {
        #[cfg(feature = "ble")]
        Transport::Ble => Ok(ble::HOOKS),
        #[cfg(feature = "classic")]
        Transport::Classic => Ok(classic::HOOKS),
        #[cfg(feature = "usb")]
        Transport::Usb => Ok(usb::HOOKS),
        #[cfg(feature = "serial")]
        Transport::Serial => Ok(serial::HOOKS),
        _ => Err(unsupported()),
    }
}

fn visit(transport: Transport, mut f: impl FnMut(Hooks) -> Result<()>) -> Result<()> {
    if transport != Transport::All {
        return f(hooks(transport)?);
    }
    for t in [
        Transport::Ble,
        Transport::Classic,
        Transport::Usb,
        Transport::Serial,
    ] {
        match hooks(t).and_then(&mut f) {
            Err(e) if e.code() == ErrorCode::Unsupported => {}
            other => other?,
        }
    }
    Ok(())
}
pub(crate) fn snapshot(t: Transport) -> Result<Vec<ALLBlueDevice>> {
    let mut list = Vec::new();
    visit(t, |h| {
        list.extend((h.snapshot)()?);
        Ok(())
    })?;
    Ok(list)
}

struct Sessions(Vec<Box<dyn DiscoveryBackend>>);
impl DiscoveryBackend for Sessions {
    fn stop(&self) {
        for backend in &self.0 {
            backend.stop();
        }
    }
}
pub(crate) fn start(
    t: Transport,
    sink: Arc<dyn DiscoverySink>,
) -> Result<Box<dyn DiscoveryBackend>> {
    let mut sessions = Sessions(Vec::new());
    if let Err(e) = visit(t, |h| {
        sessions.0.push((h.start)(sink.clone())?);
        Ok(())
    }) {
        sessions.stop();
        return Err(e);
    }
    Ok(Box::new(sessions))
}

unsafe fn open<T: Versioned>(
    opts: *const T,
    out: *mut *mut allblue_channel_t,
    backend: Option<fn(T) -> Result<ChannelHandle>>,
) -> allblue_status_t {
    status(|| {
        // SAFETY: private helper forwards the external call's writable output and versioned options.
        unsafe {
            output(out, std::ptr::null_mut())?;
            let factory = backend.ok_or_else(unsupported)?;
            let ch = factory(versioned(opts)?)?;
            output(out, Box::into_raw(Box::new(ch)))
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_ble(
    opts: *const allblue_ble_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(feature = "ble")]
    let backend = Some(ble::open as fn(_) -> _);
    #[cfg(not(feature = "ble"))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_classic(
    opts: *const allblue_classic_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(feature = "classic")]
    let backend = Some(classic::open as fn(_) -> _);
    #[cfg(not(feature = "classic"))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_usb(
    opts: *const allblue_usb_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(feature = "usb")]
    let backend = Some(usb::open as fn(_) -> _);
    #[cfg(not(feature = "usb"))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_serial(
    opts: *const allblue_serial_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(feature = "serial")]
    let backend = Some(serial::open as fn(_) -> _);
    #[cfg(not(feature = "serial"))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(opts, out_ch, backend) }
}
