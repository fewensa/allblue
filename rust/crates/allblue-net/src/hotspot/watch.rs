use super::{WifiHotspotInfo, WifiJoinCancellation};
use allblue_core::{Error, ErrorCode, Result};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Observed state of the association originally selected by this session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum WifiHotspotState {
    Connected = 0,
    Unknown = 1,
    Lost = 2,
}

pub(super) type Observer =
    Box<dyn Fn(&WifiJoinCancellation) -> Result<Option<WifiHotspotInfo>> + Send + Sync>;

#[derive(Default)]
struct Subscriber {
    last: Option<WifiHotspotState>,
    pending: VecDeque<WifiHotspotState>,
}

#[derive(Default)]
struct State {
    subscribers: BTreeMap<u64, Subscriber>,
    ticket: u64,
    running: bool,
    closed: bool,
    lost: bool,
    in_flight: Option<WifiJoinCancellation>,
}

pub(super) struct Observation {
    original: WifiHotspotInfo,
    pub(super) source: Observer,
    state: Mutex<State>,
    changed: Condvar,
}

impl Observation {
    pub(super) fn new(original: WifiHotspotInfo, source: Observer) -> Self {
        Self {
            original,
            source,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn subscribe(self: &Arc<Self>) -> Result<WifiHotspotStateWatch> {
        let mut state = self.lock();
        state.ticket += 1;
        let ticket = state.ticket;
        if !state.closed {
            let mut subscriber = Subscriber::default();
            if state.lost {
                subscriber.pending.push_back(WifiHotspotState::Lost);
            } else if !state.running {
                let observer = self.clone();
                allblue_core::spawn_worker(
                    Some("allblue-hotspot-state"),
                    Box::new(move || observer.run()),
                )
                .map_err(crate::socket_sys::error)?;
                state.running = true;
            }
            state.subscribers.insert(ticket, subscriber);
            self.changed.notify_all();
        }
        Ok(WifiHotspotStateWatch {
            monitor: self.clone(),
            ticket,
        })
    }

    pub(super) fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        state.subscribers.clear();
        self.interrupt_if_idle(&state);
    }

    fn interrupt_if_idle(&self, state: &State) {
        if state.subscribers.is_empty() {
            if let Some(cancel) = &state.in_flight {
                cancel.cancel();
            }
            self.changed.notify_all();
        }
    }

    fn run(&self) {
        let mut state = self.lock();
        while !state.subscribers.is_empty() && !state.lost {
            let ticket = state.ticket;
            let cancel = WifiJoinCancellation::default();
            state.in_flight = Some(cancel.clone());
            drop(state);
            let observed = classify(&self.original, &(self.source)(&cancel));
            state = self.lock();
            state.in_flight = None;
            if cancel.is_cancelled() {
                continue;
            }

            state.lost = observed == WifiHotspotState::Lost;
            // A later subscriber gets a new read, unless this read confirms terminal loss.
            let through = if state.lost { state.ticket } else { ticket };
            for (_, subscriber) in state.subscribers.range_mut(..=through) {
                if subscriber.last != Some(observed) {
                    subscriber.pending.push_back(observed);
                    subscriber.last = Some(observed);
                }
            }
            self.changed.notify_all();
            if !state.lost {
                state = self
                    .changed
                    .wait_timeout_while(state, Duration::from_millis(500), |s| {
                        !s.subscribers.is_empty() && s.ticket == ticket
                    })
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }
        state.running = false;
    }
}

fn ssid(value: &str) -> Option<&str> {
    (!value.is_empty() && !value.eq_ignore_ascii_case("<unknown ssid>")).then_some(value)
}

fn bssid(value: Option<&str>) -> Option<&str> {
    value.filter(|b| !matches!(*b, "" | "00:00:00:00:00:00" | "02:00:00:00:00:00"))
}

pub(super) fn classify(
    original: &WifiHotspotInfo,
    current: &Result<Option<WifiHotspotInfo>>,
) -> WifiHotspotState {
    use WifiHotspotState::*;
    let current = match current {
        Ok(Some(info)) => info,
        Ok(None) => return Lost,
        Err(_) => return Unknown,
    };
    let mut missing = false;
    let mut replaced = false;
    let mut compare = |expected: bool, found: Option<bool>| {
        if expected {
            match found {
                Some(false) => replaced = true,
                None => missing = true,
                Some(true) => {}
            }
        }
    };
    let original_ssid = ssid(&original.ssid);
    compare(
        true,
        ssid(&current.ssid).zip(original_ssid).map(|(a, b)| a == b),
    );
    let original_bssid = bssid(original.bssid.as_deref());
    compare(
        original_bssid.is_some(),
        bssid(current.bssid.as_deref())
            .zip(original_bssid)
            .map(|(a, b)| a.eq_ignore_ascii_case(b)),
    );
    let (a, b) = (&original.binding, &current.binding);
    compare(
        a.interface_name.is_some(),
        a.interface_name
            .as_ref()
            .zip(b.interface_name.as_ref())
            .map(|(a, b)| a == b),
    );
    compare(
        a.interface_index.is_some(),
        a.interface_index
            .zip(b.interface_index)
            .map(|(a, b)| a == b),
    );
    compare(
        a.android_network_handle.is_some(),
        a.android_network_handle
            .zip(b.android_network_handle)
            .map(|(a, b)| a == b),
    );
    compare(
        a.local_ip.is_some(),
        a.local_ip.zip(b.local_ip).map(|(a, b)| a == b),
    );

    if replaced {
        Lost
    } else if missing {
        Unknown
    } else {
        Connected
    }
}

/// A cancellable subscription. Dropping it stops only this watch.
pub struct WifiHotspotStateWatch {
    monitor: Arc<Observation>,
    ticket: u64,
}

impl WifiHotspotStateWatch {
    /// Wait for a transition. A zero timeout polls; `None` means the watch has ended.
    pub fn next(&self, timeout: Duration) -> Result<Option<WifiHotspotState>> {
        let state = self.monitor.lock();
        let (mut state, _) = self
            .monitor
            .changed
            .wait_timeout_while(state, timeout, |s| {
                !s.lost
                    && s.subscribers
                        .get(&self.ticket)
                        .is_some_and(|x| x.pending.is_empty())
            })
            .unwrap_or_else(|e| e.into_inner());
        let lost = state.lost;
        match state.subscribers.get_mut(&self.ticket) {
            Some(s) => match s.pending.pop_front() {
                Some(value) => Ok(Some(value)),
                None if lost => Ok(None),
                None => Err(Error::new(ErrorCode::Timeout, "No hotspot state ready")),
            },
            None => Ok(None),
        }
    }

    /// End the subscription and wake any concurrent reader.
    pub fn cancel(&self) {
        let mut state = self.monitor.lock();
        state.subscribers.remove(&self.ticket);
        self.monitor.interrupt_if_idle(&state);
        self.monitor.changed.notify_all();
    }
}

impl Drop for WifiHotspotStateWatch {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
