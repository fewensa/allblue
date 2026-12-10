use crate::{Error, ErrorCode, Result, Transport};

/// The optional transport backends compiled into a consumer of allblue-core.
pub struct DiscoveryCapabilities {
    pub ble: bool,
    pub classic: bool,
    pub usb: bool,
    pub serial: bool,
    pub net: bool,
}

impl DiscoveryCapabilities {
    pub const fn supports(&self, kind: Transport) -> bool {
        if matches!(kind, Transport::All) {
            return self.mask() != 0;
        }
        Self::target_supports(kind)
            && match kind {
                Transport::Ble => self.ble,
                Transport::Classic => self.classic,
                Transport::Usb => self.usb,
                Transport::Serial => self.serial,
                Transport::Net => self.net,
                Transport::All => false,
            }
    }

    pub const fn target_supports(kind: Transport) -> bool {
        let desktop = cfg!(any(
            windows,
            target_os = "macos",
            all(target_os = "linux", not(target_env = "ohos"))
        ));
        let ohos = cfg!(target_env = "ohos");
        match kind {
            Transport::Ble | Transport::Classic => {
                desktop || ohos || cfg!(any(target_vendor = "apple", target_os = "android"))
            }
            Transport::Usb => desktop || ohos || cfg!(target_os = "android"),
            Transport::Serial => desktop || ohos,
            Transport::Net => true,
            Transport::All => false,
        }
    }

    pub const fn mask(&self) -> u32 {
        let mut mask = 0;
        let mut i = 0;
        while i < Transport::CONCRETE.len() {
            let kind = Transport::CONCRETE[i];
            if self.supports(kind) {
                mask |= 1 << (kind as u32);
            }
            i += 1;
        }
        mask
    }

    pub fn check(&self, kind: Transport) -> Result<()> {
        if self.supports(kind) {
            return Ok(());
        }
        Err(unsupported(kind, self.mask()))
    }
}

#[cold]
#[inline(never)]
fn unsupported(kind: Transport, mask: u32) -> Error {
    let platform = match std::env::consts::OS {
        "ios" => "iOS",
        "macos" => "macOS",
        "android" => "Android",
        "linux" if cfg!(target_env = "ohos") => "HarmonyOS",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    };
    let name = kind.name();
    let message = if matches!(kind, Transport::All) {
        format!("No concrete transports are available in this ALLBlue build on {platform}.")
    } else if !DiscoveryCapabilities::target_supports(kind) {
        format!("Transport '{name}' is not supported on {platform}.")
    } else {
        let mut available = String::new();
        for item in Transport::CONCRETE {
            if mask & (1 << item as u32) != 0 {
                if !available.is_empty() {
                    available.push_str(", ");
                }
                available.push_str(item.name());
            }
        }
        let available = if available.is_empty() {
            "none"
        } else {
            &available
        };
        format!(
            "Transport '{name}' is not included in this ALLBlue build (available: {available}). Use a package that includes {name}."
        )
    };
    Error::new(ErrorCode::Unsupported, message)
}
