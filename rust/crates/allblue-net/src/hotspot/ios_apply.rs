use super::{
    lease::ConfigAction, SsidMatch, WifiHotspotConfig, WifiHotspotInfo, WifiHotspotSession,
    WifiJoinCancellation,
};
use allblue_core::{Error, ErrorCode, Result};
use std::time::{Duration, Instant};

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
pub(super) struct Applied<F: FnOnce(ConfigAction)> {
    release: Option<F>,
    temporary: bool,
    joined_here: bool,
    abandoned: Option<WifiJoinCancellation>,
}

impl<F: FnOnce(ConfigAction)> Drop for Applied<F> {
    fn drop(&mut self) {
        let cancelled = self
            .abandoned
            .as_ref()
            .is_some_and(WifiJoinCancellation::is_cancelled);
        if self.temporary || (self.joined_here && cancelled) {
            if let Some(release) = self.release.take() {
                release(ConfigAction::Remove);
            }
        }
    }
}

impl<F: FnOnce(ConfigAction) + Send + 'static> Applied<F> {
    pub(super) fn new(temporary: bool, joined_here: bool, release: F) -> Self {
        Self {
            release: Some(release),
            temporary,
            joined_here,
            abandoned: None,
        }
    }

    // Only the waiter's cancellation arms rollback. A later token cancellation
    // after timeout must not change the outcome of an abandoned apply.
    pub(super) fn on_abandon(mut self, cancelled: WifiJoinCancellation) -> Self {
        self.abandoned = Some(cancelled);
        self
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
                .inspect_err(|error| {
                    if self.joined_here && error.code() != ErrorCode::Timeout {
                        if let Some(release) = self.release.take() {
                            release(ConfigAction::Remove);
                        }
                    }
                })?;
            if let Some(details) = observed {
                if cfg.ssid.matches(&details.ssid) {
                    let mut release = self.release.take();
                    let temporary = self.temporary;
                    let joined_here = self.joined_here;
                    return Ok(WifiHotspotSession::with_rollback(
                        details,
                        move |rollback| {
                            if let Some(release) = release.take() {
                                if temporary || (joined_here && rollback) {
                                    release(ConfigAction::Remove);
                                } else if !rollback {
                                    release(ConfigAction::Keep);
                                }
                            }
                            Ok(())
                        },
                    ));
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
    fn late_apply_distinguishes_cancellation_from_timeout() {
        for temporary in [true, false] {
            for joined in [true, false] {
                for cancelled in [true, false] {
                    for queued in [true, false] {
                        let abandoned = WifiJoinCancellation::default();
                        let (tx, rx) = sync_channel(1);
                        let (removed, events) = sync_channel(1);
                        let applied = Applied::new(temporary, joined, move |action| {
                            assert!(matches!(action, ConfigAction::Remove));
                            removed.send(()).unwrap()
                        })
                        .on_abandon(abandoned.clone());
                        if cancelled {
                            abandoned.cancel();
                        }
                        if queued {
                            assert!(tx.send(applied).is_ok());
                            drop(rx);
                        } else {
                            drop(rx);
                            let _ = tx.send(applied);
                        }
                        assert_eq!(
                            events.try_recv().is_ok(),
                            temporary || (cancelled && joined)
                        );
                    }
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
                    let applied = Applied::new(temporary, joined, move |action| {
                        assert!(matches!(action, ConfigAction::Remove));
                        removed.send(()).unwrap()
                    });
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
