use crate::{ALLBlue, Result, Transport};
pub use allblue_core::DiscoveryStateWatcher;

impl ALLBlue {
    pub fn is_discovering(kind: Transport) -> Result<bool> {
        crate::check_transport(kind)?;
        Ok(allblue_core::is_discovering(kind))
    }
    pub fn watch_discovery_state(kind: Transport) -> Result<DiscoveryStateWatcher> {
        crate::check_transport(kind)?;
        Ok(DiscoveryStateWatcher::open(kind))
    }
}
