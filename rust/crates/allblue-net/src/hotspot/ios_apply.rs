use super::{
    SsidMatch, WifiHotspotConfig, WifiHotspotInfo, WifiHotspotSession, WifiJoinCancellation,
};
use allblue_core::{Error, ErrorCode, Result};
use std::time::{Duration, Instant};

pub(super) fn matched(
    cfg: WifiHotspotConfig,
    info: WifiHotspotInfo,
    remove: impl Fn(&SsidMatch) + Send + 'static,
) -> WifiHotspotSession {
    WifiHotspotSession::new(info, move || {
        if cfg.join_once {
            remove(&cfg.ssid);
        }
        Ok(())
    })
}

pub(super) fn classify(hotspot: bool, code: isize) -> Result<bool> {
    match (hotspot, code) {
        (true, 13) => Ok(false), // Already associated.
        _ => {
            let kind = match (hotspot, code) {
                (true, 7 | 10 | 14 | 16 | 17) => ErrorCode::Permission,
                (true, 0..=6 | 15) => ErrorCode::InvalidArg,
                (true, 9) => ErrorCode::Busy,
                (true, 12) => ErrorCode::Unsupported,
                _ => ErrorCode::Io,
            };
            Err(Error::new(kind, "Hotspot configuration rejected").with_os_error(code as i32))
        }
    }
}

pub(super) fn dispatch(target: &SsidMatch, exact: impl FnOnce(), prefix: impl FnOnce()) {
    match target {
        SsidMatch::Exact(_) => exact(),
        SsidMatch::Prefix(_) => prefix(),
    }
}

// Temporary configurations belong to the app even on AlreadyAssociated.
// Carry removal through the channel, polling and finally the live session.
pub(super) struct Applied<F: FnOnce()> {
    remove: Option<F>,
    rollback: Option<F>,
}

impl<F: FnOnce()> Drop for Applied<F> {
    fn drop(&mut self) {
        if let Some(remove) = self.remove.take() {
            remove();
        }
    }
}

impl<F: FnOnce() + Send + 'static> Applied<F> {
    pub(super) fn new(temporary: bool, joined_here: bool, remove: F) -> Self {
        if temporary {
            Self {
                remove: Some(remove),
                rollback: None,
            }
        } else {
            // Only a new persistent join is rolled back on cancellation or polling error.
            Self {
                remove: None,
                rollback: joined_here.then_some(remove),
            }
        }
    }

    pub(super) fn poll(
        mut self,
        cfg: &WifiHotspotConfig,
        start: Instant,
        mut current: impl FnMut(
            Duration,
            Option<&WifiJoinCancellation>,
        ) -> Result<Option<WifiHotspotInfo>>,
    ) -> Result<WifiHotspotSession> {
        let cancel = cfg.cancellation.as_ref();
        while let Some(left) = cfg.timeout.checked_sub(start.elapsed()) {
            let observed = cancel
                .map_or(Ok(()), WifiJoinCancellation::check)
                .and_then(|()| current(left, cancel))
                .inspect_err(|_| {
                    if let Some(rollback) = self.rollback.take() {
                        rollback();
                    }
                })?;
            if let Some(details) = observed {
                if cfg.ssid.matches(&details.ssid) {
                    let mut release = self.remove.take();
                    return Ok(WifiHotspotSession::new(details, move || {
                        if let Some(remove) = release.take() {
                            remove();
                        }
                        Ok(())
                    }));
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(Error::timeout())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn only_hotspot_code_13_is_already_associated() {
        assert!(!classify(true, 13).unwrap());
        assert_eq!(classify(false, 13).unwrap_err().code(), ErrorCode::Io);
        assert_eq!(classify(true, 7).unwrap_err().code(), ErrorCode::Permission);
    }

    #[test]
    fn removal_uses_the_original_match_kind() {
        dispatch(
            &SsidMatch::Exact("Printer".into()),
            || (),
            || panic!("prefix"),
        );
        dispatch(
            &SsidMatch::Prefix("Print".into()),
            || panic!("exact"),
            || (),
        );
    }

    #[test]
    fn abandoned_apply_removes_only_temporary_configurations() {
        for temporary in [true, false] {
            for joined in [true, false] {
                for queued in [true, false] {
                    let (tx, rx) = sync_channel(1);
                    let (removed, events) = sync_channel(1);
                    let applied =
                        Applied::new(temporary, joined, move || removed.send(()).unwrap());
                    if queued {
                        assert!(tx.send(applied).is_ok());
                        drop(rx);
                    } else {
                        drop(rx);
                        let _ = tx.send(applied);
                    }
                    assert_eq!(events.try_recv().is_ok(), temporary);
                }
            }
        }
    }

    #[test]
    fn polling_cleanup_respects_ownership() {
        for temporary in [true, false] {
            for joined in [true, false] {
                for reason in [ErrorCode::Cancelled, ErrorCode::Io, ErrorCode::Timeout] {
                    let mut cfg = WifiHotspotConfig::new(SsidMatch::Exact("Printer".into()));
                    cfg.join_once = temporary;
                    let mut start = Instant::now();
                    if reason == ErrorCode::Cancelled {
                        let cancel = WifiJoinCancellation::default();
                        cancel.cancel();
                        cfg.cancellation = Some(cancel);
                    } else if reason == ErrorCode::Timeout {
                        start -= cfg.timeout + Duration::from_secs(1);
                    }
                    let (removed, events) = sync_channel(1);
                    let applied =
                        Applied::new(temporary, joined, move || removed.send(()).unwrap());
                    let result = applied.poll(&cfg, start, |_, _| {
                        Err(Error::new(ErrorCode::Io, "poll failed"))
                    });
                    assert_eq!(result.err().unwrap().code(), reason);
                    assert_eq!(
                        events.try_recv().is_ok(),
                        temporary || (joined && reason != ErrorCode::Timeout)
                    );
                }
            }
        }
    }
}
