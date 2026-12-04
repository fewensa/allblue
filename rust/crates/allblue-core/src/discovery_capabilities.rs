use crate::{Error, ErrorCode, Result, Transport};

pub struct DiscoveryCapabilities {
    pub ble: bool,
    pub classic: bool,
    pub usb: bool,
    pub serial: bool,
    pub net: bool,
}
impl DiscoveryCapabilities {
    pub fn check(&self, kind: Transport) -> Result<()> {
        let radio = cfg!(any(
            windows,
            target_vendor = "apple",
            target_os = "linux",
            target_os = "android"
        ));
        let desktop = cfg!(any(windows, target_os = "macos", target_os = "linux"));
        let enabled = match kind {
            Transport::Ble => self.ble && radio,
            Transport::Classic => self.classic && radio,
            Transport::Usb => self.usb && (desktop || cfg!(target_os = "android")),
            Transport::Serial => self.serial && desktop,
            Transport::Net => self.net,
            Transport::All => [
                Transport::Ble,
                Transport::Classic,
                Transport::Usb,
                Transport::Serial,
                Transport::Net,
            ]
            .into_iter()
            .any(|k| self.check(k).is_ok()),
        };
        enabled.then_some(()).ok_or_else(|| {
            Error::new(
                ErrorCode::Unsupported,
                "Discovery unavailable for this transport",
            )
        })
    }
}
