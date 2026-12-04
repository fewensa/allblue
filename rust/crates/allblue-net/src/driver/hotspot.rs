use crate::{HotspotLease, NetworkBinding, WifiHotspotConfig};
use allblue_core::{Error, ErrorCode, OpenControl, Result};
use std::sync::Arc;

pub(super) fn prepare_hotspot(
    bind: &mut Option<NetworkBinding>,
    wifi: Option<WifiHotspotConfig>,
    interactive: bool,
    control: &OpenControl,
) -> Result<Option<Arc<HotspotLease>>> {
    let Some(wifi) = wifi else { return Ok(None) };
    if bind.is_some() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Specify wifi or an explicit network binding",
        ));
    }
    let lease = crate::hotspot::acquire_with_control(wifi, interactive, control)?;
    *bind = Some(lease.info().binding.clone());
    Ok(Some(Arc::new(lease)))
}
