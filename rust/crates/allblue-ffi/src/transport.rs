mod access;
mod open_control;
use crate::abi::*;
use crate::boundary::{invalid, output, status, versioned};
use crate::channel::ChannelHandle;
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, OpenControl, Result,
    Transport,
};
pub(crate) use open_control::{allblue_open_control_t, clone_control};
use std::sync::Arc;

pub(crate) fn unavailable_transport(kind: Transport) -> Error {
    allblue_sdk::check_transport(kind)
        .err()
        .unwrap_or_else(|| Error::new(ErrorCode::Unsupported, "Transport operation unsupported"))
}

pub(crate) fn selector(value: i32) -> Result<Transport> {
    match value {
        0 => Ok(Transport::All),
        1 => Ok(Transport::Ble),
        2 => Ok(Transport::Classic),
        3 => Ok(Transport::Usb),
        4 => Ok(Transport::Serial),
        5 => Ok(Transport::Net),
        _ => Err(invalid("Unknown transport")),
    }
}

type Snapshot = fn() -> Result<Vec<ALLBlueDevice>>;
type Start = fn(Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>;
struct Hooks {
    snapshot: Snapshot,
    start: Start,
}
#[cfg(all(
    feature = "ble",
    any(
        windows,
        target_vendor = "apple",
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android"
    )
))]
mod ble;
#[cfg(all(
    feature = "classic",
    any(
        windows,
        target_vendor = "apple",
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android"
    )
))]
mod classic;
#[cfg(target_vendor = "apple")]
mod corebluetooth;
#[cfg(any(
    feature = "ble",
    feature = "classic",
    feature = "usb",
    feature = "serial"
))]
mod options;
#[cfg(feature = "serial")]
mod serial;
#[cfg(feature = "usb")]
mod usb;

fn hooks(transport: Transport) -> Result<Hooks> {
    allblue_sdk::check_transport(transport)?;
    match transport {
        #[cfg(all(
            feature = "ble",
            any(
                windows,
                target_vendor = "apple",
                all(target_os = "linux", not(target_env = "ohos")),
                target_env = "ohos",
                target_os = "android"
            )
        ))]
        Transport::Ble => Ok(ble::HOOKS),
        #[cfg(all(
            feature = "classic",
            any(
                windows,
                target_vendor = "apple",
                all(target_os = "linux", not(target_env = "ohos")),
                target_env = "ohos",
                target_os = "android"
            )
        ))]
        Transport::Classic => Ok(classic::HOOKS),
        #[cfg(all(feature = "usb", not(target_os = "ios")))]
        Transport::Usb => Ok(usb::HOOKS),
        #[cfg(all(feature = "serial", not(target_os = "ios")))]
        Transport::Serial => Ok(serial::HOOKS),
        #[cfg(feature = "net")]
        Transport::Net => Ok(Hooks {
            snapshot: || Ok(Vec::new()),
            start: |sink| allblue_sdk::net::NetDiscoveryProvider::start(Default::default(), sink),
        }),
        _ => Err(Error::new(ErrorCode::Internal, "Missing discovery backend")),
    }
}

// A missing system bus or radio may surface as an I/O error from a native adapter.
fn unavailable(t: Transport, error: &Error) -> bool {
    error.code() == ErrorCode::Unsupported
        || (matches!(t, Transport::Ble | Transport::Classic)
            && matches!(
                error.code(),
                ErrorCode::NotFound | ErrorCode::Disconnected | ErrorCode::Io
            ))
}

struct TransportSink {
    transport: Transport,
    downstream: Arc<dyn DiscoverySink>,
}

impl DiscoverySink for TransportSink {
    fn push_device(&self, device: ALLBlueDevice) {
        self.downstream.push_device(device);
    }
    fn report_error(&self, error: Error) {
        if !unavailable(self.transport, &error) {
            self.downstream.report_error(error);
        }
    }
}

fn visit(transport: Transport, mut f: impl FnMut(Transport, Hooks) -> Result<()>) -> Result<()> {
    if transport != Transport::All {
        return f(transport, hooks(transport)?);
    }
    allblue_sdk::check_transport(transport)?;
    for &t in allblue_sdk::supported_transports() {
        match hooks(t).and_then(|h| f(t, h)) {
            Err(e) if unavailable(t, &e) => {}
            other => other?,
        }
    }
    Ok(())
}
pub(crate) fn snapshot(t: Transport) -> Result<Vec<ALLBlueDevice>> {
    #[cfg(test)]
    if let Some(rows) = crate::discovery_regression::fixture() {
        return Ok(rows);
    }
    let mut list = Vec::new();
    visit(t, |_, h| {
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
static SCANS: std::sync::LazyLock<allblue_core::DiscoverySessions> =
    std::sync::LazyLock::new(Default::default);

pub(crate) fn start_with_access(
    t: Transport,
    sink: Arc<dyn DiscoverySink>,
    interactive: bool,
) -> Result<Box<dyn DiscoveryBackend>> {
    start_with_access_control(t, sink, interactive, &OpenControl::new(None)?)
}

pub(crate) fn start_with_access_control(
    t: Transport,
    sink: Arc<dyn DiscoverySink>,
    interactive: bool,
    control: &OpenControl,
) -> Result<Box<dyn DiscoveryBackend>> {
    control.remaining()?;
    #[cfg(test)]
    if let Some(rows) = crate::discovery_regression::fixture() {
        return Ok(crate::discovery_regression::start(sink, rows));
    }
    let mut sessions = Sessions(Vec::new());
    if let Err(e) = visit(t, |transport, h| {
        let access = allblue_sdk::ALLBlue::access_with_control(
            allblue_sdk::AccessRequest::discover(transport),
            interactive,
            control,
        )?;
        if t == Transport::All
            && (transport == Transport::Net || access.require(interactive).is_err())
        {
            return Ok(());
        }
        access.require(interactive)?;
        control.remaining()?;
        let destination: Arc<dyn DiscoverySink> = if t == Transport::All {
            Arc::new(TransportSink {
                transport,
                downstream: sink.clone(),
            })
        } else {
            sink.clone()
        };
        sessions
            .0
            .push(SCANS.subscribe(transport, true, destination, h.start)?);
        Ok(())
    })
    .and_then(|()| control.remaining().map(|_| ()))
    {
        sessions.stop();
        return Err(e);
    }
    Ok(Box::new(sessions))
}

unsafe fn open<T: Versioned>(
    kind: Transport,
    opts: *const T,
    out: *mut *mut allblue_channel_t,
    backend: Option<unsafe fn(T) -> Result<ChannelHandle>>,
) -> allblue_status_t {
    status(|| {
        // SAFETY: private helper forwards the external call's writable output and versioned options.
        unsafe {
            output(out, std::ptr::null_mut())?;
            if !(cfg!(all(target_os = "android", feature = "serial")) && kind == Transport::Serial)
            {
                allblue_sdk::check_transport(kind)?;
            }
            let options = versioned(opts)?;
            let ch = backend.ok_or_else(|| unavailable_transport(kind))?(options)?;
            output(out, Box::into_raw(Box::new(ch)))
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_ble(
    opts: *const allblue_ble_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(all(
        feature = "ble",
        any(
            windows,
            target_vendor = "apple",
            all(target_os = "linux", not(target_env = "ohos")),
            target_env = "ohos",
            target_os = "android"
        )
    ))]
    let backend = Some(ble::open as unsafe fn(_) -> _);
    #[cfg(not(all(
        feature = "ble",
        any(
            windows,
            target_vendor = "apple",
            all(target_os = "linux", not(target_env = "ohos")),
            target_env = "ohos",
            target_os = "android"
        )
    )))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(Transport::Ble, opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_classic(
    opts: *const allblue_classic_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(all(
        feature = "classic",
        any(
            windows,
            target_vendor = "apple",
            all(target_os = "linux", not(target_env = "ohos")),
            target_env = "ohos",
            target_os = "android"
        )
    ))]
    let backend = Some(classic::open as unsafe fn(_) -> _);
    #[cfg(not(all(
        feature = "classic",
        any(
            windows,
            target_vendor = "apple",
            all(target_os = "linux", not(target_env = "ohos")),
            target_env = "ohos",
            target_os = "android"
        )
    )))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(Transport::Classic, opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_usb(
    opts: *const allblue_usb_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(all(feature = "usb", not(target_os = "ios")))]
    let backend = Some(usb::open as unsafe fn(_) -> _);
    #[cfg(not(all(feature = "usb", not(target_os = "ios"))))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(Transport::Usb, opts, out_ch, backend) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_serial(
    opts: *const allblue_serial_open_opts_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    #[cfg(all(feature = "serial", not(target_os = "ios")))]
    let backend = Some(serial::open as unsafe fn(_) -> _);
    #[cfg(not(all(feature = "serial", not(target_os = "ios"))))]
    let backend = None;
    // SAFETY: the caller supplies versioned options and writable channel storage.
    unsafe { open(Transport::Serial, opts, out_ch, backend) }
}

#[cfg(test)]
#[path = "../tests/unit/transport_capabilities.rs"]
mod transport_capabilities;

#[cfg(all(
    test,
    feature = "ble",
    feature = "serial",
    target_os = "linux",
    not(target_env = "ohos")
))]
#[path = "../tests/unit/partial_discovery.rs"]
mod partial_discovery;

#[cfg(feature = "ble")]
pub(crate) unsafe fn ble_write_request(
    characteristic: *const std::ffi::c_char,
    response: i32,
    mode: allblue_core::WriteMode,
) -> Result<allblue_ble::BleWriteRequest> {
    Ok(allblue_ble::BleWriteRequest {
                characteristic_uuid: // SAFETY: the caller borrows a NUL-terminated UUID, or passes null.
                unsafe { options::string(characteristic) }?
                    .map(|s| s.parse())
                    .transpose()?,
                with_response: match response {
                    -1 => None,
                    0 => Some(false),
                    1 => Some(true),
                    _ => return Err(invalid("Invalid response mode")),
                },
                mode,
            })
}

/// Write within the selected service. response is -1 for automatic, 0 for unacknowledged, 1 for acknowledged.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_write_characteristic(
    ch: *mut allblue_channel_t,
    characteristic: *const std::ffi::c_char,
    response: i32,
    write_mode: i32,
    data: *const u8,
    len: usize,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        // SAFETY: all pointers are borrowed for this synchronous write.
        unsafe {
            use crate::boundary::{handle, input, mode};
            let req = ble_write_request(characteristic, response, mode(write_mode)?)?;
            allblue_ble::BleChannelDriver::write_characteristic(
                &handle(ch)?.core,
                input(data, len)?,
                req,
            )
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = (ch, characteristic, response, write_mode, data, len);
            Err(unavailable_transport(Transport::Ble))
        }
    })
}

#[cfg(all(
    feature = "classic",
    any(
        windows,
        target_vendor = "apple",
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android"
    )
))]
pub(crate) fn start_classic(
    sink: Arc<dyn DiscoverySink>,
    include_cached: bool,
) -> Result<Box<dyn DiscoveryBackend>> {
    SCANS.subscribe(Transport::Classic, include_cached, sink, move |sink| {
        classic::start(sink, include_cached)
    })
}
#[cfg(not(all(
    feature = "classic",
    any(
        windows,
        target_vendor = "apple",
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android"
    )
)))]
pub(crate) fn start_classic(
    _: Arc<dyn DiscoverySink>,
    _: bool,
) -> Result<Box<dyn DiscoveryBackend>> {
    Err(unavailable_transport(Transport::Classic))
}
