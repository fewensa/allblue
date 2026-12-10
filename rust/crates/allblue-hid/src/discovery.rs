use crate::report_queue::{lock, Queue, CAPACITY};
use crate::{
    ALLBlueHidDevice, ALLBlueHidInfo, HidDeviceWatcher, HidError, HidErrorCode, HidResult,
    HidWatcher,
};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::task::Waker;
use std::time::Duration;

type Filter = Box<dyn Fn(&ALLBlueHidInfo) -> bool + Send>;
struct Member {
    filter: Mutex<Option<Filter>>,
    queue: Arc<Queue<ALLBlueHidInfo>>,
}
struct Session {
    generation: Arc<()>,
    source: HidDeviceWatcher,
    members: Vec<Arc<Member>>,
}
#[derive(Default)]
struct Registry {
    running: Option<Session>,
    observers: Vec<Weak<Queue<bool>>>,
}
static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

impl Registry {
    fn notify(&mut self) -> Vec<Waker> {
        let active = self.running.is_some();
        let mut wakes = Vec::new();
        self.observers.retain(|w| {
            let Some(queue) = w.upgrade() else {
                return false;
            };
            wakes.extend(queue.enqueue(active));
            true
        });
        wakes
    }
    fn current(&mut self, generation: &Arc<()>) -> Option<&mut Session> {
        self.running
            .as_mut()
            .filter(|s| Arc::ptr_eq(&s.generation, generation))
    }
    // The raw monitor has no application callbacks. Stop it before publishing
    // inactivity or allowing another caller to install its successor.
    fn finish(&mut self) -> Vec<Waker> {
        if let Some(session) = self.running.take() {
            session.source.queue.close(HidError::disconnected());
            drop(session.source);
        }
        self.notify()
    }
}
fn wake(wakes: Vec<Waker>) {
    for w in wakes {
        w.wake();
    }
}

struct Subscription {
    generation: Arc<()>,
    member: Arc<Member>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let mut registry = lock(&REGISTRY);
        let Some(session) = registry.current(&self.generation) else {
            return;
        };
        session.members.retain(|m| !Arc::ptr_eq(m, &self.member));
        if session.members.is_empty() {
            let wakes = registry.finish();
            drop(registry);
            wake(wakes);
        }
    }
}

fn deliver(generation: Arc<()>, source: Arc<Queue<ALLBlueHidInfo>>) {
    loop {
        let next = source.take(None, |_| Ok(())).map(|(_, item)| item);
        let mut registry = lock(&REGISTRY);
        let Some(session) = registry.current(&generation) else {
            return;
        };
        let members = session.members.clone();
        let device = match next {
            Ok(device) => device,
            Err(error) => {
                let wakes = registry.finish();
                drop(registry);
                wake(wakes);
                for m in members {
                    m.queue.close(error.clone());
                }
                return;
            }
        };
        drop(registry);
        for m in members {
            let matches = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                lock(&m.filter).as_ref().is_none_or(|f| f(&device))
            }));
            match matches {
                Ok(true) => {
                    if let Some(w) = m.queue.enqueue(device.clone()) {
                        w.wake();
                    }
                }
                Ok(false) => {}
                Err(_) => m.queue.close(HidError::new(
                    HidErrorCode::Internal,
                    "HID discovery filter panicked",
                )),
            }
        }
    }
}

pub(crate) fn subscribe(
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    subscribe_with(filter, || {
        crate::backend::platform::discover(None::<fn(&ALLBlueHidInfo) -> bool>)
    })
}

fn subscribe_with(
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
    start: impl FnOnce() -> HidResult<HidDeviceWatcher>,
) -> HidResult<HidDeviceWatcher> {
    let member = Arc::new(Member {
        filter: Mutex::new(filter.map(|f| Box::new(f) as Filter)),
        queue: Queue::new(CAPACITY),
    });
    let mut registry = lock(&REGISTRY);
    let mut wakes = Vec::new();
    let generation = if let Some(session) = registry.running.as_mut() {
        session.members.push(member.clone());
        session.generation.clone()
    } else {
        let generation = Arc::new(());
        let source = start()?;
        let publisher = generation.clone();
        let input = source.queue.clone();
        std::thread::Builder::new()
            .name("hid-discovery-delivery".into())
            .spawn(move || deliver(publisher, input))?;
        registry.running = Some(Session {
            generation: generation.clone(),
            source,
            members: vec![member.clone()],
        });
        wakes = registry.notify();
        generation
    };
    drop(registry);
    wake(wakes);
    Ok(HidWatcher {
        queue: member.queue.clone(),
        _subscription: Some(Box::new(Subscription { generation, member })),
    })
}

/// Current HID discovery activity followed by changes. Observation starts no backend.
pub struct HidDiscoveryStateWatcher(Arc<Queue<bool>>);
impl HidDiscoveryStateWatcher {
    pub fn next_state(&self, wait: bool) -> Option<bool> {
        self.0
            .take((!wait).then_some(Duration::ZERO), |_| Ok(()))
            .ok()
            .map(|(_, v)| v)
    }
    pub fn stop(&self) {
        self.0.stop();
    }
}
impl Iterator for HidDiscoveryStateWatcher {
    type Item = bool;
    fn next(&mut self) -> Option<bool> {
        self.next_state(true)
    }
}
impl futures_core::Stream for HidDiscoveryStateWatcher {
    type Item = bool;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<bool>> {
        self.0.poll(cx)
    }
}

fn supported() -> HidResult<()> {
    if cfg!(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    )) {
        Ok(())
    } else {
        Err(HidError::new(
            HidErrorCode::Unsupported,
            "Native HID discovery unavailable on this system",
        ))
    }
}
impl ALLBlueHidDevice {
    pub fn is_discovering() -> HidResult<bool> {
        supported()?;
        Ok(lock(&REGISTRY).running.is_some())
    }
    pub fn watch_discovery_state() -> HidResult<HidDiscoveryStateWatcher> {
        supported()?;
        let mut registry = lock(&REGISTRY);
        let queue = Queue::new(usize::MAX);
        queue.enqueue(registry.running.is_some());
        registry.observers.retain(|w| w.strong_count() > 0);
        registry.observers.push(Arc::downgrade(&queue));
        Ok(HidDiscoveryStateWatcher(queue))
    }
}

#[cfg(test)]
#[path = "../tests/unit/discovery_session.rs"]
mod tests;
