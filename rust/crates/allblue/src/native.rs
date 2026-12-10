use crate::{ALLBlueDevice, Error, ErrorCode, Result, Transport};
use allblue_core::{DiscoveryBackend, DiscoverySink};
use std::sync::Arc;

#[cfg(feature = "ble")]
fn ble() -> Result<Box<dyn allblue_ble::BleBackend>> {
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        windows,
        target_vendor = "apple",
        target_os = "android"
    ))]
    {
        Ok(Box::new(allblue_ble::backend::default_backend()))
    }
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        windows,
        target_vendor = "apple",
        target_os = "android"
    )))]
    {
        crate::check_transport(Transport::Ble).and(Err(Error::new(
            ErrorCode::Internal,
            "Missing transport backend",
        )))
    }
}

#[cfg(feature = "classic")]
fn classic() -> Result<Box<dyn allblue_classic::ClassicBackend>> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        Ok(Box::<allblue_classic::backend::NativeBackend>::default())
    }
    #[cfg(any(
        windows,
        target_vendor = "apple",
        target_os = "android",
        target_env = "ohos"
    ))]
    {
        Ok(Box::new(allblue_classic::backend::NativeBackend))
    }
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        windows,
        target_vendor = "apple",
        target_os = "android"
    )))]
    {
        crate::check_transport(Transport::Classic).and(Err(Error::new(
            ErrorCode::Internal,
            "Missing transport backend",
        )))
    }
}

#[cfg(all(test, feature = "usb"))]
#[path = "../tests/unit/usb_identity.rs"]
mod usb_fixture;
#[cfg(all(test, feature = "usb"))]
pub(crate) use usb_fixture::{open_usb, usb};
#[cfg(all(not(test), feature = "usb"))]
pub(crate) fn usb() -> Result<&'static dyn allblue_usb::UsbTransportBackend> {
    #[cfg(windows)]
    {
        Ok(&allblue_usb::backend::WindowsAutoBackend)
    }
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos"
    ))]
    {
        Ok(&allblue_usb::backend::NativeUsbBackend)
    }
    #[cfg(target_env = "ohos")]
    {
        Ok(&allblue_usb::backend::ohos::OhosUsbBackend)
    }
    #[cfg(target_os = "android")]
    {
        Ok(&allblue_usb::backend::android_host::AndroidUsbBackend)
    }
    #[cfg(not(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "macos",
        target_os = "android"
    )))]
    {
        crate::check_transport(Transport::Usb).and(Err(Error::new(
            ErrorCode::Internal,
            "Missing transport backend",
        )))
    }
}

#[cfg(feature = "serial")]
fn serial() -> Result<&'static dyn allblue_serial::SerialBackend> {
    #[cfg(windows)]
    {
        Ok(&allblue_serial::backend::WindowsComBackend)
    }
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos"
    ))]
    {
        Ok(&allblue_serial::backend::UnixTermiosBackend)
    }
    #[cfg(target_env = "ohos")]
    {
        Ok(&allblue_serial::backend::ohos::OhosSerialBackend)
    }
    #[cfg(target_os = "android")]
    {
        Ok(&allblue_serial::backend::AndroidUsbSerialBackend)
    }
    #[cfg(not(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "macos",
        target_os = "android"
    )))]
    {
        crate::check_transport(Transport::Serial).and(Err(Error::new(
            ErrorCode::Internal,
            "Missing transport backend",
        )))
    }
}

#[cfg(feature = "ble")]
pub(crate) fn open_ble(ep: crate::ble::BleEndpoint) -> Result<allblue_core::Channel> {
    crate::ble::BleDriver::open(ble()?.as_ref(), ep)
}
#[cfg(feature = "classic")]
pub(crate) fn open_classic(ep: crate::classic::ClassicEndpoint) -> Result<allblue_core::Channel> {
    crate::classic::ClassicDriver::open(classic()?.as_ref(), ep)
}
#[cfg(all(not(test), feature = "usb"))]
pub(crate) use allblue_usb::open_usb;
#[cfg(feature = "serial")]
pub(crate) fn open_serial(ep: allblue_serial::SerialEndpoint) -> Result<allblue_core::Channel> {
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    return crate::serial::SerialDriver::open(allblue_serial::backend::serial_backend(&ep), ep);
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    )))]
    crate::serial::SerialDriver::open(serial()?, ep)
}

pub(crate) fn snapshot(kind: Transport) -> Result<Vec<ALLBlueDevice>> {
    crate::check_transport(kind)?;
    match kind {
        #[cfg(feature = "ble")]
        Transport::Ble => allblue_ble::devices(ble()?.as_ref(), None),
        #[cfg(feature = "classic")]
        Transport::Classic => allblue_classic::devices(classic()?.as_ref(), None),
        #[cfg(feature = "usb")]
        Transport::Usb => allblue_usb::devices(usb()?, None),
        #[cfg(feature = "serial")]
        Transport::Serial => serial()?.list_ports(),
        // Network discovery needs explicit probe or service options.
        #[cfg(feature = "net")]
        Transport::Net => Ok(Vec::new()),
        _ => Err(Error::new(ErrorCode::Internal, "Missing snapshot backend")),
    }
}

#[cfg(any(feature = "ble", feature = "classic"))]
struct RadioSink(Arc<dyn DiscoverySink>);
#[cfg(feature = "ble")]
impl allblue_ble::ScanSink for RadioSink {
    fn advertisement(&self, ad: allblue_ble::Advertisement) {
        self.0.push_device(ad.into());
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}
#[cfg(feature = "classic")]
impl allblue_classic::discovery::ScanSink for RadioSink {
    fn complete(&self) {
        self.0.complete();
    }
    fn found(&self, device: allblue_classic::ClassicDevice) {
        self.0.push_device(device.into());
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}

pub(crate) fn scan(
    kind: Transport,
    sink: Arc<dyn DiscoverySink>,
) -> Result<Box<dyn DiscoveryBackend>> {
    crate::check_transport(kind)?;
    #[cfg(feature = "net")]
    if kind == Transport::Net {
        return crate::net::NetDiscoveryProvider::start(Default::default(), sink);
    }
    static SCANS: std::sync::LazyLock<allblue_core::DiscoverySessions> =
        std::sync::LazyLock::new(Default::default);
    SCANS.subscribe(kind, true, sink, move |sink| start_scan(kind, sink))
}
fn start_scan(kind: Transport, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
    match kind {
        #[cfg(feature = "ble")]
        Transport::Ble => ble()?.start_scan(Arc::new(RadioSink(sink))),
        #[cfg(feature = "classic")]
        Transport::Classic => {
            let backend = classic()?;
            for device in backend.devices()? {
                sink.push_device(device.into());
            }
            backend.start_scan(Arc::new(RadioSink(sink)))
        }
        #[cfg(feature = "usb")]
        Transport::Usb => allblue_usb::start_scan(usb()?, sink, None),
        #[cfg(feature = "serial")]
        Transport::Serial => serial()?.watch_ports(sink),
        _ => {
            let _ = sink;
            Err(Error::new(ErrorCode::Internal, "Missing discovery backend"))
        }
    }
}
