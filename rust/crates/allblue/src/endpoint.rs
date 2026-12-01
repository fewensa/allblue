use crate::{ALLBlueDevice, Error, ErrorCode, InboundSink, RawDriver, Result, Transport};
use std::sync::Arc;

type DriverFactory = Box<dyn FnOnce(Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>> + Send>;

/// A native endpoint or a factory that attaches a custom driver to the channel.
pub enum Endpoint {
    #[cfg(feature = "ble")]
    Ble(crate::ble::BleEndpoint),
    #[cfg(feature = "classic")]
    Classic(crate::classic::ClassicEndpoint),
    #[cfg(feature = "usb")]
    Usb(crate::usb::UsbEndpoint),
    #[cfg(feature = "serial")]
    Serial(crate::serial::SerialEndpoint),
    Custom(DriverFactory),
}

#[cfg(feature = "ble")]
impl From<crate::ble::BleEndpoint> for Endpoint {
    fn from(ep: crate::ble::BleEndpoint) -> Self {
        Self::Ble(ep)
    }
}
#[cfg(feature = "classic")]
impl From<crate::classic::ClassicEndpoint> for Endpoint {
    fn from(ep: crate::classic::ClassicEndpoint) -> Self {
        Self::Classic(ep)
    }
}
#[cfg(feature = "usb")]
impl From<crate::usb::UsbEndpoint> for Endpoint {
    fn from(ep: crate::usb::UsbEndpoint) -> Self {
        Self::Usb(ep)
    }
}
#[cfg(feature = "serial")]
impl From<crate::serial::SerialEndpoint> for Endpoint {
    fn from(ep: crate::serial::SerialEndpoint) -> Self {
        Self::Serial(ep)
    }
}
#[cfg(feature = "serial")]
impl From<allblue_serial::SerialEndpoint> for Endpoint {
    fn from(ep: allblue_serial::SerialEndpoint) -> Self {
        Self::Serial(crate::serial::SerialEndpoint(ep))
    }
}

pub trait ALLBlueDeviceExt {
    fn to_endpoint(&self) -> Result<Endpoint>;
}
impl ALLBlueDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<Endpoint> {
        match self.transport {
            #[cfg(feature = "ble")]
            Transport::Ble => allblue_ble::BleDeviceExt::to_endpoint(self).map(Into::into),
            #[cfg(feature = "classic")]
            Transport::Classic => {
                allblue_classic::ClassicDeviceExt::to_endpoint(self).map(Into::into)
            }
            #[cfg(feature = "usb")]
            Transport::Usb => allblue_usb::UsbDeviceExt::to_endpoint(self).map(Into::into),
            #[cfg(feature = "serial")]
            Transport::Serial => allblue_serial::SerialDeviceExt::to_endpoint(self).map(Into::into),
            Transport::All => Err(Error::new(
                ErrorCode::InvalidArg,
                "A device requires a concrete transport",
            )),
            #[allow(unreachable_patterns)]
            _ => Err(crate::native::unsupported()),
        }
    }
}
