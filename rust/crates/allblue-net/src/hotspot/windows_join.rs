use super::WifiRadioInfo;
use allblue_core::Result;
use std::sync::{Condvar, Mutex};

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

    pub(super) fn after_completion(&self, mut cleanup: impl FnMut() -> Result<bool>) {
        let phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        let final_state = self
            .changed
            .wait_while(phase, |p| matches!(p, Phase::Waiting | Phase::Connecting))
            .unwrap_or_else(|e| e.into_inner());
        let connected = *final_state == Phase::Connected;
        drop(final_state);
        if connected {
            while self.connected() && matches!(cleanup(), Ok(false)) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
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
                attempt.after_completion(|| {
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
            attempt.after_completion(|| panic!("replacement was disconnected"));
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
            attempt.after_completion(|| panic!("unowned interface"));
        }
        let attempt = Attempt::default();
        attempt.observe(Event::Start(true));
        attempt.observe(Event::Complete(true));
        attempt.observe(Event::Disconnected);
        assert!(attempt.ended());
    }
}
