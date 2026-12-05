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
    #[cfg(feature = "net")]
    Tcp(crate::net::TcpEndpoint),
    #[cfg(feature = "net")]
    Udp(crate::net::UdpEndpoint),
    Custom(DriverFactory),
}

impl Endpoint {
    pub(crate) fn check_transport(&self) -> Result<()> {
        match self {
            #[cfg(feature = "ble")]
            Self::Ble(_) => crate::check_transport(Transport::Ble),
            #[cfg(feature = "classic")]
            Self::Classic(_) => crate::check_transport(Transport::Classic),
            #[cfg(feature = "usb")]
            Self::Usb(_) => crate::check_transport(Transport::Usb),
            // Android supports explicit tty and USB serial opens without desktop discovery.
            #[cfg(all(feature = "serial", target_os = "android"))]
            Self::Serial(_) => Ok(()),
            #[cfg(all(feature = "serial", not(target_os = "android")))]
            Self::Serial(_) => crate::check_transport(Transport::Serial),
            #[cfg(feature = "net")]
            Self::Tcp(_) | Self::Udp(_) => crate::check_transport(Transport::Net),
            Self::Custom(_) => Ok(()),
        }
    }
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

#[cfg(feature = "net")]
impl From<crate::net::TcpEndpoint> for Endpoint {
    fn from(ep: crate::net::TcpEndpoint) -> Self {
        Self::Tcp(ep)
    }
}
#[cfg(feature = "net")]
impl From<crate::net::UdpEndpoint> for Endpoint {
    fn from(ep: crate::net::UdpEndpoint) -> Self {
        Self::Udp(ep)
    }
}

impl From<crate::CustomEndpoint> for Endpoint {
    fn from(ep: crate::CustomEndpoint) -> Self {
        Self::Custom(Box::new(move |sink| ep.attach(sink)))
    }
}

pub trait ALLBlueDeviceExt {
    fn to_endpoint(&self) -> Result<Endpoint>;
}
impl ALLBlueDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<Endpoint> {
        // A standalone Android picker can return USB serial devices without desktop discovery.
        let android_serial = cfg!(all(target_os = "android", feature = "serial"))
            && self.transport == Transport::Serial;
        if self.transport != Transport::All && !android_serial {
            crate::check_transport(self.transport)?;
        }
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
            #[cfg(feature = "net")]
            Transport::Net => match &self.detail {
                crate::DeviceDetail::Net(n) => {
                    let bind = crate::net::NetworkBinding::from_detail(n);
                    Ok(match n.protocol {
                        crate::NetProtocol::Tcp => {
                            let mut ep = crate::net::TcpEndpoint::new(&n.host, n.port);
                            ep.bind = bind;
                            ep.into()
                        }
                        crate::NetProtocol::Udp => {
                            let mut ep = crate::net::UdpEndpoint::new(&n.host, n.port);
                            ep.bind = bind;
                            ep.into()
                        }
                    })
                }
                _ => Err(Error::new(ErrorCode::InvalidArg, "Missing network detail")),
            },
            Transport::All => Err(Error::new(
                ErrorCode::InvalidArg,
                "A device requires a concrete transport",
            )),
            #[allow(unreachable_patterns)]
            _ => Err(Error::new(ErrorCode::Internal, "Missing transport backend")),
        }
    }
}
