//! Activity follows SDK-owned discovery sessions. Reading or watching a selector
//! never starts a backend or enumerates devices.
use crate::Transport;
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak};

#[derive(Default)]
struct Registry {
    counts: [usize; 6],
    observers: Vec<Weak<Observer>>,
}

static ACTIVITY: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn is_discovering(kind: Transport) -> bool {
    lock(&ACTIVITY).counts[kind as usize] != 0
}

fn change(kind: Transport, begin: bool) -> Vec<std::task::Waker> {
    let mut reg = lock(&ACTIVITY);
    let mut changed = [false; 6];
    for key in [Transport::All, kind] {
        let i = key as usize;
        let old = reg.counts[i];
        reg.counts[i] = if begin { old + 1 } else { old - 1 };
        changed[i] = (old == 0) != (reg.counts[i] == 0);
    }
    #[allow(unused_mut)]
    let mut wake = Vec::new();
    reg.observers.retain(|weak| {
        let Some(observer) = weak.upgrade() else {
            return false;
        };
        if changed[observer.kind as usize] {
            let mut queue = lock(&observer.queue);
            if queue.closed {
                return false;
            }
            // Every transition flips the Boolean. Store an event count instead
            // of allocating a queue entry for each unconsumed transition.
            queue.pending += 1;
            observer.ready.notify_all();
            #[cfg(feature = "async")]
            if let Some(waker) = queue.waker.take() {
                wake.push(waker);
            }
        }
        true
    });
    wake
}

/// A lease acquired only after a concrete backend starts successfully.
pub struct DiscoveryLease(Transport);
impl DiscoveryLease {
    pub fn begin(kind: Transport) -> Self {
        assert_ne!(
            kind,
            Transport::All,
            "a discovery backend must have a concrete transport"
        );
        let (lease, wake) = Self::begin_deferred(kind);
        for w in wake {
            w.wake();
        }
        lease
    }
    pub(crate) fn begin_deferred(kind: Transport) -> (Self, Vec<std::task::Waker>) {
        (Self(kind), change(kind, true))
    }
}
impl Drop for DiscoveryLease {
    fn drop(&mut self) {
        for w in change(self.0, false) {
            w.wake();
        }
    }
}

struct Queue {
    next: bool,
    pending: u64,
    closed: bool,
    #[cfg(feature = "async")]
    waker: Option<std::task::Waker>,
}
impl Queue {
    fn take(&mut self) -> Option<bool> {
        if self.pending == 0 {
            return None;
        }
        self.pending -= 1;
        let value = self.next;
        self.next = !value;
        Some(value)
    }
}
struct Observer {
    kind: Transport,
    queue: Mutex<Queue>,
    ready: Condvar,
}

/// Delivers current activity followed by each transition in order.
pub struct DiscoveryStateWatcher(Arc<Observer>);
impl DiscoveryStateWatcher {
    pub fn open(kind: Transport) -> Self {
        let mut reg = lock(&ACTIVITY);
        let observer = Arc::new(Observer {
            kind,
            queue: Mutex::new(Queue {
                next: reg.counts[kind as usize] != 0,
                pending: 1,
                closed: false,
                #[cfg(feature = "async")]
                waker: None,
            }),
            ready: Condvar::new(),
        });
        reg.observers.retain(|obs| obs.strong_count() != 0);
        reg.observers.push(Arc::downgrade(&observer));
        Self(observer)
    }
    pub fn try_next(&self) -> Option<bool> {
        lock(&self.0.queue).take()
    }
    pub fn wait_next(&self) -> Option<bool> {
        let queue = lock(&self.0.queue);
        self.0
            .ready
            .wait_while(queue, |q| !q.closed && q.pending == 0)
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }
    pub fn close(&self) {
        let mut q = lock(&self.0.queue);
        q.closed = true;
        q.pending = 0;
        self.0.ready.notify_all();
        #[cfg(feature = "async")]
        let wake = q.waker.take();
        drop(q);
        #[cfg(feature = "async")]
        if let Some(waker) = wake {
            waker.wake();
        }
    }
}
impl Iterator for DiscoveryStateWatcher {
    type Item = bool;
    fn next(&mut self) -> Option<bool> {
        self.wait_next()
    }
}
#[cfg(feature = "async")]
impl futures_core::Stream for DiscoveryStateWatcher {
    type Item = bool;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<bool>> {
        let mut q = lock(&self.0.queue);
        if let Some(value) = q.take() {
            return std::task::Poll::Ready(Some(value));
        }
        if q.closed {
            return std::task::Poll::Ready(None);
        }
        q.waker = Some(cx.waker().clone());
        std::task::Poll::Pending
    }
}
