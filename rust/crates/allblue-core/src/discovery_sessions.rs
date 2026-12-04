use crate::{
    ALLBlueDevice, DiscoveryBackend, DiscoveryLease, DiscoverySink, Error, Result, Transport,
};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

type Sink = Arc<dyn DiscoverySink>;
type Backend = Box<dyn DiscoveryBackend>;

#[derive(Default)]
struct State {
    ended: bool,
    starting: bool,
    stopping: bool,
    members: Vec<Arc<Member>>,
    backend: Option<Backend>,
    activity: Option<DiscoveryLease>,
}
#[derive(Default)]
struct Scan(Mutex<State>, Condvar);

struct Member(Sink);

impl Scan {
    fn end(&self, error: Option<Error>) {
        let (members, lease) = {
            let mut state = lock(&self.0);
            if state.ended {
                return;
            }
            state.ended = true;
            (std::mem::take(&mut state.members), state.activity.take())
        };
        drop(lease);
        for member in members {
            match &error {
                Some(e) => member.0.report_error(e.clone()),
                None => member.0.complete(),
            }
        }
    }

    fn remove(&self, member: &Arc<Member>) {
        let (backend, activity) = {
            let mut state = lock(&self.0);
            state.members.retain(|m| !Arc::ptr_eq(m, member));
            if !state.members.is_empty() {
                return;
            }
            state.ended = true;
            let backend = state.backend.take();
            state.stopping |= state.starting || backend.is_some();
            (backend, state.activity.take())
        };
        if let Some(backend) = backend {
            backend.stop();
            drop(backend);
            drop(activity);
            self.settled();
        }
    }

    fn settled(&self) {
        lock(&self.0).stopping = false;
        self.1.notify_all();
    }

    fn wait_for_stop(&self) {
        let _settled = self
            .1
            .wait_while(lock(&self.0), |state| state.stopping)
            .unwrap_or_else(|p| p.into_inner());
    }

    fn start(
        self: &Arc<Self>,
        transport: Transport,
        start: impl FnOnce(Sink) -> Result<Backend>,
        initiator: Option<&Arc<Member>>,
    ) -> Result<()> {
        {
            let mut state = lock(&self.0);
            if state.ended {
                state.starting = false;
                drop(state);
                self.settled();
                return Ok(());
            }
        }
        let publisher = Arc::new(Publisher(Arc::downgrade(self)));
        match start(publisher) {
            Ok(backend) => {
                let mut state = lock(&self.0);
                state.starting = false;
                if state.stopping {
                    drop(state);
                    backend.stop();
                    drop(backend);
                    self.settled();
                    return Ok(());
                }
                let mut wake = Vec::new();
                if !state.ended {
                    let (lease, waiting) = DiscoveryLease::begin_deferred(transport);
                    state.activity = Some(lease);
                    wake = waiting;
                }
                state.backend = Some(backend);
                drop(state);
                for w in wake {
                    w.wake();
                }
                Ok(())
            }
            Err(error) => {
                let mut state = lock(&self.0);
                state.starting = false;
                if let Some(initiator) = initiator {
                    state.members.retain(|m| !Arc::ptr_eq(m, initiator));
                }
                drop(state);
                self.end(Some(error.clone()));
                self.settled();
                Err(error)
            }
        }
    }
}

// Backends may retain their sink until stop, so that sink cannot own the scan.
struct Publisher(Weak<Scan>);
impl DiscoverySink for Publisher {
    fn push_device(&self, device: ALLBlueDevice) {
        if let Some(scan) = self.0.upgrade() {
            let members = lock(&scan.0).members.clone();
            for member in members {
                member.0.push_device(device.clone());
            }
        }
    }
    fn complete(&self) {
        if let Some(scan) = self.0.upgrade() {
            scan.end(None);
        }
    }
    fn report_error(&self, error: Error) {
        if let Some(scan) = self.0.upgrade() {
            scan.end(Some(error));
        }
    }
}

struct Subscription {
    scan: Arc<Scan>,
    member: Arc<Member>,
}
impl DiscoveryBackend for Subscription {
    fn stop(&self) {
        self.scan.remove(&self.member);
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Share compatible native monitors while keeping subscriber filters outside
/// the provider. Different selectors or Classic cache policies use separate scans.
#[derive(Default)]
pub struct DiscoverySessions(Mutex<HashMap<(Transport, bool), Weak<Scan>>>);
impl DiscoverySessions {
    pub fn subscribe(
        &self,
        transport: Transport,
        include_cached: bool,
        sink: Sink,
        start: impl FnOnce(Sink) -> Result<Backend> + Send + 'static,
    ) -> Result<Backend> {
        let key = (transport, include_cached);
        let member = Arc::new(Member(sink));
        let scan = {
            let mut slots = lock(&self.0);
            let existing = slots.get(&key).and_then(Weak::upgrade);
            let mut predecessor = None;
            if let Some(existing) = existing {
                let mut state = lock(&existing.0);
                if state.stopping {
                    predecessor = Some(existing.clone());
                }
                if !state.ended {
                    state.members.push(member.clone());
                    drop(state);
                    return Ok(Box::new(Subscription {
                        scan: existing,
                        member,
                    }));
                }
            }
            let scan = Arc::new(Scan::default());
            {
                let mut state = lock(&scan.0);
                state.starting = true;
                state.members.push(member.clone());
            }
            if let Some(previous) = predecessor {
                // A stop may be draining the callback that subscribed. Reserve the next
                // generation now and let its worker wait off the callback thread.
                // Publish only after spawn succeeds, so a failed spawn preserves the old slot.
                let next = scan.clone();
                crate::spawn_worker(
                    Some("allblue-discovery-restart"),
                    Box::new(move || {
                        previous.wait_for_stop();
                        let _ = next.start(transport, start, None);
                    }),
                )
                .map_err(|e| Error::new(crate::ErrorCode::Io, e.to_string()))?;
                slots.insert(key, Arc::downgrade(&scan));
                return Ok(Box::new(Subscription { scan, member }));
            }
            slots.insert(key, Arc::downgrade(&scan));
            scan
        };
        scan.start(transport, start, Some(&member))?;
        Ok(Box::new(Subscription { scan, member }))
    }
}
