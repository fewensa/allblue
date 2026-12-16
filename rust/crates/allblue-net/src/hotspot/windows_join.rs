use super::WifiRadioInfo;
use allblue_core::{ErrorCode, Result};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub(super) const CALLER_BUDGET: Duration = Duration::from_millis(150);

pub(super) type Connection = (String, WifiRadioInfo, i32);

// WlanDisconnect acts on the whole interface. A failed query, a pending
// connection or a replacement profile does not establish ownership.
pub(super) fn selected(
    current: Result<Option<Connection>>,
    target: &str,
    mode: i32,
) -> Result<Option<WifiRadioInfo>> {
    Ok(current?
        .and_then(|(ssid, radio, actual)| (ssid == target && actual == mode).then_some(radio)))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Waiting,
    Connecting,
    Connected,
    Ended,
}

#[derive(Default)]
pub(super) struct Attempt {
    phase: Mutex<Phase>,
    changed: Condvar,
}

pub(super) enum Event {
    Start(bool),
    Complete(bool),
    Disconnected,
    Superseded,
}

impl Attempt {
    pub(super) fn observe(&self, event: Event) {
        use Phase::*;
        let mut phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        *phase = match (*phase, event) {
            (Waiting, Event::Start(true)) => Connecting,
            // Even another start for the same SSID and mode is a new request.
            (_, Event::Start(_) | Event::Superseded) => Ended,
            (Connecting, Event::Complete(true)) => Connected,
            (Connecting, Event::Complete(false)) | (Connected, Event::Disconnected) => Ended,
            _ => return,
        };
        self.changed.notify_all();
    }

    pub(super) fn connected(&self) -> bool {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) == Phase::Connected
    }

    pub(super) fn ended(&self) -> bool {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) == Phase::Ended
    }

    pub(super) fn cancel_if_selected(
        &self,
        current: Result<Option<Connection>>,
        target: &str,
        mode: i32,
        disconnect: impl FnOnce() -> Result<()>,
    ) -> Result<bool> {
        let Some(current) = current? else {
            // The completion notification can precede the interface update.
            return Ok(!self.connected());
        };
        if selected(Ok(Some(current)), target, mode)?.is_some() && self.connected() {
            disconnect()?;
        }
        Ok(true)
    }

    pub(super) fn after_completion(
        &self,
        deadline: Instant,
        mut cleanup: impl FnMut() -> Result<bool>,
    ) {
        // Waiting for the terminal notification and polling for the interface
        // update share one budget. Both waits wake on supersession.
        let phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        let (mut phase, _) = self
            .changed
            .wait_timeout_while(
                phase,
                deadline.saturating_duration_since(Instant::now()),
                |p| matches!(p, Phase::Waiting | Phase::Connecting),
            )
            .unwrap_or_else(|e| e.into_inner());
        while *phase == Phase::Connected && Instant::now() < deadline {
            drop(phase);
            match cleanup() {
                Ok(false) => (),
                Err(error)
                    if matches!(
                        error.code(),
                        ErrorCode::Io | ErrorCode::Busy | ErrorCode::Timeout
                    ) => {}
                _ => return,
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            phase = self
                .changed
                .wait_timeout_while(
                    self.phase.lock().unwrap_or_else(|e| e.into_inner()),
                    remaining.min(Duration::from_millis(50)),
                    |p| *p == Phase::Connected,
                )
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allblue_core::Error;

    #[test]
    fn failed_query_cannot_authorize_disconnect_of_a_replacement() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        for current in [
            Err(Error::timeout()),
            Ok(None),
            Ok(Some(("Office".into(), WifiRadioInfo::default(), 1))),
            Ok(Some(("Printer".into(), WifiRadioInfo::default(), 0))),
        ] {
            let _ = attempt
                .cancel_if_selected(current, "Printer", 1, || panic!("disconnected replacement"));
        }
    }

    #[test]
    fn cancelled_pending_join_cleans_up_late_success() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        assert!(!attempt.connected());
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let mut disconnected = false;
                let mut observations =
                    [None, Some(("Printer".into(), WifiRadioInfo::default(), 1))].into_iter();
                attempt.after_completion(Instant::now() + Duration::from_secs(2), || {
                    attempt.cancel_if_selected(
                        Ok(observations.next().unwrap()),
                        "Printer",
                        1,
                        || {
                            disconnected = true;
                            Ok(())
                        },
                    )
                });
                disconnected
            });
            attempt.observe(Event::Complete(true));
            assert!(worker.join().unwrap());
        });
    }

    #[test]
    fn same_ssid_replacement_during_status_query_invalidates_the_result() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        let current = Ok(Some(("Printer".into(), WifiRadioInfo::default(), 1)));
        attempt.observe(Event::Start(true));
        attempt
            .cancel_if_selected(current, "Printer", 1, || panic!("disconnected replacement"))
            .unwrap();
    }

    #[test]
    fn a_new_start_supersedes_even_the_same_ssid_and_mode() {
        for already_connected in [true, false] {
            let attempt = Attempt::default();
            attempt.observe(Event::Start(true));
            if already_connected {
                attempt.observe(Event::Complete(true));
            }
            attempt.observe(Event::Start(true));
            attempt.observe(Event::Complete(true));
            assert!(attempt.ended());
            attempt.after_completion(Instant::now() + Duration::from_secs(2), || {
                panic!("replacement was disconnected")
            });
        }
    }

    #[test]
    fn failed_or_superseded_request_never_authorizes_cleanup() {
        for event in [
            Event::Complete(false),
            Event::Superseded,
            Event::Start(false),
        ] {
            let attempt = Attempt::default();
            attempt.observe(Event::Start(true));
            attempt.observe(event);
            assert!(attempt.ended());
            attempt.after_completion(Instant::now() + Duration::from_secs(2), || {
                panic!("unowned interface")
            });
        }
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        attempt.observe(Event::Disconnected);
        assert!(attempt.ended());
    }

    #[test]
    fn missing_completion_releases_the_waiter_within_the_caller_budget() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        let (done, finished) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let deadline = Instant::now() + CALLER_BUDGET;
            attempt.after_completion(deadline, || panic!("no completion was received"));
            assert!(Instant::now() >= deadline);
            done.send(()).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn unavailable_interface_retries_only_until_the_deadline() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        let deadline = Instant::now() + Duration::from_millis(250);
        let mut queries = 0;
        attempt.after_completion(deadline, || {
            queries += 1;
            assert!(queries < 20, "cleanup ignored its budget");
            attempt.cancel_if_selected(Ok(None), "Printer", 1, || panic!("no observed network"))
        });
        assert!(queries > 1);
        assert!(Instant::now() >= deadline);
    }

    #[test]
    fn transient_error_requires_a_fresh_match_before_disconnect() {
        for ssid in ["Printer", "Office"] {
            let attempt = Attempt::default();
            attempt.observe(Event::Start(true));
            attempt.observe(Event::Complete(true));
            let mut observations = [
                Err(Error::new(ErrorCode::Io, "temporary query failure")),
                Ok(Some((ssid.to_owned(), WifiRadioInfo::default(), 1))),
            ]
            .into_iter();
            let mut disconnects = 0;
            attempt.after_completion(Instant::now() + Duration::from_secs(2), || {
                attempt.cancel_if_selected(observations.next().unwrap(), "Printer", 1, || {
                    disconnects += 1;
                    Ok(())
                })
            });
            assert_eq!(observations.len(), 0);
            assert_eq!(disconnects, usize::from(ssid == "Printer"));
        }
    }

    #[test]
    fn supersession_stops_retries_after_a_query_error() {
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        let mut queries = 0;
        attempt.after_completion(Instant::now() + Duration::from_secs(2), || {
            queries += 1;
            attempt.observe(Event::Start(true));
            Err(Error::timeout())
        });
        assert_eq!(queries, 1);
    }
}
