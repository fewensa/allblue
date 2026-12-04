use crate::{
    ALLBlueDevice, DiscoveryBackend, DiscoveryLease, DiscoverySink, Error, Result, Transport,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

type Sink = Arc<dyn DiscoverySink>;
type Backend = Box<dyn DiscoveryBackend>;

#[derive(Default)]
struct State {
    ended: bool,
    stopping: bool,
    members: Vec<Arc<Member>>,
    backend: Option<Backend>,
    activity: Option<DiscoveryLease>,
}
#[derive(Default)]
struct Scan(Mutex<State>);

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
            if backend.is_some() {
                state.stopping = true;
            }
            (backend, state.activity.take())
        };
        if let Some(backend) = backend {
            backend.stop();
            lock(&self.0).stopping = false;
        }
        drop(activity);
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
        start: impl FnOnce(Sink) -> Result<Backend>,
    ) -> Result<Backend> {
        let key = (transport, include_cached);
        let member = Arc::new(Member(sink));
        let scan = {
            let mut slots = lock(&self.0);
            if let Some(existing) = slots.get(&key).and_then(Weak::upgrade) {
                let mut state = lock(&existing.0);
                if state.stopping {
                    return Err(Error::new(
                        crate::ErrorCode::Busy,
                        "Previous discovery is still stopping",
                    ));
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
            lock(&scan.0).members.push(member.clone());
            slots.insert(key, Arc::downgrade(&scan));
            scan
        };
        let publisher = Arc::new(Publisher(Arc::downgrade(&scan)));
        match start(publisher) {
            Ok(backend) => {
                let mut state = lock(&scan.0);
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
                Ok(Box::new(Subscription { scan, member }))
            }
            Err(error) => {
                // The initiating caller receives startup failure in its return value.
                // Only subscribers which already received a lease need a callback.
                lock(&scan.0).members.retain(|m| !Arc::ptr_eq(m, &member));
                scan.end(Some(error.clone()));
                Err(error)
            }
        }
    }
}
