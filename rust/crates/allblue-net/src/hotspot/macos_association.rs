use super::{WifiHotspotConfig, WifiHotspotInfo};
use allblue_core::{Error, Result};
use std::time::{Duration, Instant};

// CoreWLAN can report association before the interface has an address.
// Roll back a new association on failure, even for a requested persistent join.
pub(super) fn confirm(
    cfg: &WifiHotspotConfig,
    selected: &str,
    borrowed: bool,
    mut current: impl FnMut() -> Result<Option<WifiHotspotInfo>>,
    disassociate: impl FnOnce(),
) -> Result<WifiHotspotInfo> {
    let start = Instant::now();
    loop {
        if let Some(error) = cfg
            .cancellation
            .as_ref()
            .and_then(|token| token.check().err())
        {
            break Err(error);
        }
        if start.elapsed() >= cfg.timeout {
            break Err(Error::timeout());
        }
        if let Ok(Some(details)) = current() {
            if details.ssid == selected {
                break Ok(details);
            }
        }
        std::thread::sleep(
            Duration::from_millis(50).min(cfg.timeout.saturating_sub(start.elapsed())),
        );
    }
    .inspect_err(|_| {
        if !borrowed {
            disassociate();
        }
    })
}
