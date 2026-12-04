use crate::{ALLBlue, Result, Transport};
pub use allblue_core::DiscoveryStateWatcher;

const CAPABILITIES: allblue_core::DiscoveryCapabilities = allblue_core::DiscoveryCapabilities {
    ble: cfg!(feature = "ble"),
    classic: cfg!(feature = "classic"),
    usb: cfg!(feature = "usb"),
    serial: cfg!(feature = "serial"),
    net: cfg!(feature = "net"),
};
impl ALLBlue {
    pub fn is_discovering(kind: Transport) -> Result<bool> {
        CAPABILITIES.check(kind)?;
        Ok(allblue_core::is_discovering(kind))
    }
    pub fn watch_discovery_state(kind: Transport) -> Result<DiscoveryStateWatcher> {
        CAPABILITIES.check(kind)?;
        Ok(DiscoveryStateWatcher::open(kind))
    }
}
