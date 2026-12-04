use crate::{ClassicDetail, ClassicDevice};
use allblue_core::{Error, ErrorCode, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
        Arc, Mutex, PoisonError,
    },
    thread::{self, ThreadId},
    time::Instant,
};

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod winrt;

/// Options for the incremental Windows Classic AssociationEndpoint watcher.
#[derive(Clone, Copy, Debug)]
pub struct WindowsClassicDiscoveryOptions {
    /// Absolute cutoff for starting application callbacks, including watcher startup.
    pub deadline: Instant,
    /// Deliver device records from the initial enumeration, which can include cached peers.
    pub include_initial: bool,
    /// Only deliver devices that Windows reports as paired.
    pub paired_only: bool,
}

impl WindowsClassicDiscoveryOptions {
    pub fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            include_initial: true,
            paired_only: false,
        }
    }
}

/// The phase of the Windows watcher when it reported a record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WindowsClassicProvenance {
    /// Initial enumeration, which can include both cached and newly found peers.
    InitialEnumeration,
    /// A later watcher change, which can reflect local metadata or other OS activity.
    WatcherChange,
}

/// A Windows Classic watcher record. Neither provenance variant proves a radio sighting.
#[derive(Clone, Debug)]
pub struct WindowsClassicObservation {
    /// The unmodified WinRT AssociationEndpoint ID and known device metadata.
    pub device: ClassicDevice,
    /// When ALLBlue entered the WinRT callback, on the same clock as the scan deadline.
    pub received_at: Instant,
    pub provenance: WindowsClassicProvenance,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum WindowsClassicEvent {
    Added(WindowsClassicObservation),
    Updated(WindowsClassicObservation),
    /// A previously delivered device left the watcher or the pairing filter.
    Removed(WindowsClassicObservation),
    /// Windows reported its initial enumeration boundary.
    InitialEnumerationCompleted {
        received_at: Instant,
    },
}

/// A running incremental Windows Classic watcher. Dropping it stops delivery.
pub struct WindowsClassicScan {
    gate: Arc<DeliveryGate>,
    sender: SyncSender<Input>,
    worker: ThreadId,
}

impl WindowsClassicScan {
    /// Stop delivery. If called outside the callback, waits for an active callback
    /// to finish. Windows can still be draining native callbacks after this returns.
    pub fn stop(&self) {
        self.gate.stopped.store(true, Ordering::Release);
        let _ = self.sender.try_send(Input::Stop);
        if thread::current().id() != self.worker {
            drop(
                self.gate
                    .callback
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }

    fn spawn<P>(
        options: WindowsClassicDiscoveryOptions,
        callback: impl FnMut(Result<WindowsClassicEvent>) + Send + 'static,
        start: impl FnOnce(Ingress) -> Result<P> + Send + 'static,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Result<Self> {
        if now() >= options.deadline {
            return Err(Error::new(
                ErrorCode::Timeout,
                "Classic scan deadline elapsed",
            ));
        }
        let (sender, receiver) = mpsc::sync_channel(256);
        let gate = Arc::new(DeliveryGate::default());
        let ingress = Ingress {
            sender: sender.clone(),
            state: Arc::new(IngressState::default()),
            gate: gate.clone(),
            deadline: options.deadline,
        };
        let now = Arc::new(now);
        let provider_now = now.clone();
        let state = ingress.state.clone();
        let (provider_lifetime, provider_stop) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("classic-winrt-watcher".into())
            .spawn(move || {
                if ingress.active(provider_now()) {
                    match start(ingress.clone()) {
                        Ok(_provider) => {
                            let _ = provider_stop.recv();
                        }
                        Err(error) => ingress.send(Input::End(Err(error))),
                    }
                }
            })
            .map_err(|error| Error::new(ErrorCode::Io, error.to_string()))?;
        let delivery = gate.clone();
        let worker = thread::Builder::new()
            .name("classic-winrt-delivery".into())
            .spawn(move || {
                let _provider_lifetime = provider_lifetime;
                deliver(options, &delivery, &state, receiver, || now(), callback);
            })
            .map_err(|error| {
                gate.stopped.store(true, Ordering::Release);
                Error::new(ErrorCode::Io, error.to_string())
            })?;
        Ok(Self {
            gate,
            sender,
            worker: worker.thread().id(),
        })
    }
}

impl Drop for WindowsClassicScan {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
impl super::windows_rfcomm::WindowsRfcomm {
    /// Stream Windows Classic AssociationEndpoint inventory and change events.
    ///
    /// The provider reads identity directly from each WinRT event. It does not wait
    /// for the Win32 inquiry batch or query devices individually by address. WinRT
    /// controls when it reports a device. These events cannot establish a current
    /// BR/EDR inquiry sighting. The legacy discovery API and its MAC IDs are separate.
    ///
    /// The callback runs on the delivery worker, receives asynchronous provider
    /// errors, and may call `stop`. Keep it short so it does not delay following events.
    pub fn start_incremental_discovery(
        &self,
        options: WindowsClassicDiscoveryOptions,
        callback: impl FnMut(Result<WindowsClassicEvent>) + Send + 'static,
    ) -> Result<WindowsClassicScan> {
        WindowsClassicScan::spawn(options, callback, winrt::Watcher::start, Instant::now)
    }
}

#[derive(Default)]
struct DeliveryGate {
    stopped: AtomicBool,
    callback: Mutex<()>,
}

impl DeliveryGate {
    fn dispatch(&self, deadline: Instant, now: &impl Fn() -> Instant, callback: impl FnOnce()) {
        let _fence = self.callback.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.stopped.load(Ordering::Acquire) && now() < deadline {
            callback();
        }
    }
}

#[derive(Default)]
struct IngressState {
    overflow: AtomicBool,
    sequence: Mutex<Sequence>,
}

#[derive(Default)]
struct Sequence {
    next: u64,
    enumeration_completed: Option<Instant>,
}

#[derive(Clone)]
struct Ingress {
    sender: SyncSender<Input>,
    state: Arc<IngressState>,
    gate: Arc<DeliveryGate>,
    deadline: Instant,
}

impl Ingress {
    fn active(&self, at: Instant) -> bool {
        !self.gate.stopped.load(Ordering::Acquire) && at < self.deadline
    }

    fn stamp(&self, now: Instant) -> Stamp {
        let mut sequence = self
            .state
            .sequence
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        sequence.next += 1;
        Stamp {
            order: sequence.next,
            received_at: now,
            provenance: if sequence
                .enumeration_completed
                .is_some_and(|boundary| now >= boundary)
            {
                WindowsClassicProvenance::WatcherChange
            } else {
                WindowsClassicProvenance::InitialEnumeration
            },
        }
    }

    fn enumeration_completed(&self, received_at: Instant) {
        self.state
            .sequence
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .enumeration_completed = Some(received_at);
        self.send(Input::EnumerationCompleted(received_at));
    }

    fn send(&self, input: Input) {
        if !self.gate.stopped.load(Ordering::Acquire)
            && matches!(self.sender.try_send(input), Err(TrySendError::Full(_)))
        {
            self.state.overflow.store(true, Ordering::Release);
            // Wake the worker if it drained the full queue before this flag was set.
            let _ = self.sender.try_send(Input::Stop);
        }
    }
}

#[derive(Clone, Copy)]
struct Stamp {
    order: u64,
    received_at: Instant,
    provenance: WindowsClassicProvenance,
}

enum Input {
    Device {
        stamp: Stamp,
        id: String,
        change: Change,
    },
    EnumerationCompleted(Instant),
    End(Result<()>),
    Stop,
}

enum Change {
    Upsert {
        name: Option<String>,
        paired: Option<bool>,
    },
    Removed,
}

fn deliver(
    options: WindowsClassicDiscoveryOptions,
    gate: &DeliveryGate,
    state: &IngressState,
    receiver: Receiver<Input>,
    now: impl Fn() -> Instant,
    mut callback: impl FnMut(Result<WindowsClassicEvent>),
) {
    let mut peers = HashMap::<String, Peer>::new();
    while !gate.stopped.load(Ordering::Acquire) {
        let at = now();
        if at >= options.deadline {
            break;
        }
        let input = match receiver.recv_timeout(options.deadline.duration_since(at)) {
            Ok(input) => input,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if state.overflow.load(Ordering::Acquire) {
            gate.dispatch(options.deadline, &now, || {
                callback(Err(Error::new(
                    ErrorCode::Busy,
                    "Classic discovery event queue overflow",
                )));
            });
            break;
        }
        let event = match input {
            Input::Device { stamp, id, change } if stamp.received_at < options.deadline => {
                let peer = peers.entry(id.clone()).or_default();
                peer.observe(id, stamp, change, options)
            }
            Input::Device { .. } => None,
            Input::EnumerationCompleted(received_at) if received_at < options.deadline => {
                Some(WindowsClassicEvent::InitialEnumerationCompleted { received_at })
            }
            Input::EnumerationCompleted(_) => None,
            Input::End(result) => {
                if let Err(error) = result {
                    gate.dispatch(options.deadline, &now, || callback(Err(error)));
                }
                break;
            }
            Input::Stop => break,
        };
        if let Some(event) = event {
            gate.dispatch(options.deadline, &now, || callback(Ok(event)));
        }
    }
}

#[derive(Default)]
struct Peer {
    latest: Option<Stamp>,
    removed_at: Option<Stamp>,
    name: Option<(Stamp, String)>,
    paired: Option<(Stamp, bool)>,
    delivered: Option<ClassicDevice>,
}

impl Stamp {
    fn is_after(self, other: Self) -> bool {
        (self.received_at, self.order) > (other.received_at, other.order)
    }

    fn observation(self, device: ClassicDevice) -> WindowsClassicObservation {
        WindowsClassicObservation {
            device,
            received_at: self.received_at,
            provenance: self.provenance,
        }
    }
}

fn record_field<T>(field: &mut Option<(Stamp, T)>, stamp: Stamp, value: Option<T>) {
    if let Some(value) = value {
        if field.as_ref().is_none_or(|(last, _)| stamp.is_after(*last)) {
            *field = Some((stamp, value));
        }
    }
}

impl Peer {
    fn observe(
        &mut self,
        id: String,
        stamp: Stamp,
        change: Change,
        options: WindowsClassicDiscoveryOptions,
    ) -> Option<WindowsClassicEvent> {
        if self
            .removed_at
            .is_some_and(|removed| !stamp.is_after(removed))
        {
            return None;
        }
        let newest = self.latest.is_none_or(|latest| stamp.is_after(latest));
        match change {
            Change::Removed if newest => {
                self.latest = Some(stamp);
                self.removed_at = Some(stamp);
                self.name = None;
                self.paired = None;
                return self.take_removed(stamp);
            }
            Change::Removed => return None,
            Change::Upsert { name, paired } => {
                record_field(&mut self.name, stamp, name);
                record_field(&mut self.paired, stamp, paired);
                if newest {
                    self.latest = Some(stamp);
                }
            }
        }
        // A delayed callback can supply a missing field even after a later update
        // to the same ID. The newest watcher record determines the phase and timestamp.
        let latest = self.latest?;
        if !options.include_initial
            && latest.provenance == WindowsClassicProvenance::InitialEnumeration
        {
            return None;
        }
        let (_, paired) = self.paired?;
        if options.paired_only && !paired {
            return self.take_removed(latest);
        }
        let device = ClassicDevice {
            id,
            name: self
                .name
                .as_ref()
                .map(|(_, name)| name)
                .filter(|name| !name.is_empty())
                .cloned(),
            detail: ClassicDetail {
                paired,
                class_of_device: None,
                rssi: None,
                spp_uuids: Vec::new(),
                mfi_protocols: Vec::new(),
            },
        };
        match self.delivered.replace(device.clone()) {
            Some(previous) if previous.name == device.name && previous.detail.paired == paired => {
                None
            }
            Some(_) => Some(WindowsClassicEvent::Updated(latest.observation(device))),
            None => Some(WindowsClassicEvent::Added(latest.observation(device))),
        }
    }

    fn take_removed(&mut self, stamp: Stamp) -> Option<WindowsClassicEvent> {
        self.delivered
            .take()
            .map(|device| WindowsClassicEvent::Removed(stamp.observation(device)))
    }
}
