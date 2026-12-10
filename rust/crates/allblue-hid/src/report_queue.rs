use crate::{HidError, HidErrorCode, HidReport, HidResult};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

pub(crate) const CAPACITY: usize = 256;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct State<T> {
    items: VecDeque<T>,
    terminal: Option<HidError>,
    waker: Option<Waker>,
}

/// One bounded queue per consumer. Inspecting a report can fail (short
/// destination), in which case that report stays at the head for a retry.
pub(crate) struct Queue<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
    capacity: usize,
}

impl<T> Queue<T> {
    pub(crate) fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                items: VecDeque::new(),
                terminal: None,
                waker: None,
            }),
            ready: Condvar::new(),
            capacity,
        })
    }

    pub(crate) fn enqueue(&self, item: T) -> Option<Waker> {
        let waker = {
            let mut s = lock(&self.state);
            if s.terminal.is_some() {
                return None;
            }
            if s.items.len() == self.capacity {
                s.items.pop_front();
            }
            s.items.push_back(item);
            s.waker.take()
        };
        self.ready.notify_one();
        waker
    }

    #[cfg(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    ))]
    pub(crate) fn push(&self, item: T) {
        let waker = self.enqueue(item);
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub(crate) fn stop(&self) {
        self.finish(HidError::disconnected(), true);
    }
    pub(crate) fn close(&self, err: HidError) {
        self.finish(err, false);
    }
    fn finish(&self, err: HidError, discard: bool) {
        let mut s = lock(&self.state);
        if discard {
            s.items.clear();
        }
        s.terminal.get_or_insert(err);
        let waker = s.waker.take();
        drop(s);
        self.ready.notify_all();
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub(crate) fn clear(&self) {
        lock(&self.state).items.clear();
    }

    pub(crate) fn take<R>(
        &self,
        timeout: Option<Duration>,
        inspect: impl FnOnce(&T) -> HidResult<R>,
    ) -> HidResult<(R, T)> {
        let empty = |s: &mut State<T>| s.items.is_empty() && s.terminal.is_none();
        let guard = lock(&self.state);
        let mut s = match timeout {
            None => self
                .ready
                .wait_while(guard, empty)
                .unwrap_or_else(|e| e.into_inner()),
            Some(t) => {
                self.ready
                    .wait_timeout_while(guard, t, empty)
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
        };
        if let Some(front) = s.items.front() {
            let result = inspect(front);
            if result.is_err() {
                self.ready.notify_one();
            }
            let value = result?;
            if let Some(item) = s.items.pop_front() {
                return Ok((value, item));
            }
        }
        Err(s
            .terminal
            .clone()
            .unwrap_or_else(|| HidError::new(HidErrorCode::Timeout, "HID read timed out")))
    }

    pub(crate) fn terminal_error(&self) -> Option<HidError> {
        lock(&self.state).terminal.clone()
    }

    pub(crate) fn poll(&self, cx: &Context<'_>) -> Poll<Option<T>> {
        let mut s = lock(&self.state);
        if let Some(item) = s.items.pop_front() {
            Poll::Ready(Some(item))
        } else if s.terminal.is_some() {
            Poll::Ready(None)
        } else {
            s.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

struct Subscribers {
    watchers: Vec<Weak<Queue<HidReport>>>,
    terminal: Option<HidError>,
}

pub(crate) struct Reports {
    pub(crate) reads: Arc<Queue<HidReport>>,
    subscribers: Mutex<Subscribers>,
    capacity: usize,
}
impl Reports {
    pub(crate) fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            reads: Queue::new(capacity),
            subscribers: Mutex::new(Subscribers {
                watchers: Vec::new(),
                terminal: None,
            }),
            capacity,
        })
    }

    pub(crate) fn watch(&self) -> Arc<Queue<HidReport>> {
        let q = Queue::new(self.capacity);
        let mut s = lock(&self.subscribers);
        if let Some(error) = &s.terminal {
            q.close(error.clone());
        } else {
            s.watchers.retain(|w| w.strong_count() > 0);
            s.watchers.push(Arc::downgrade(&q));
        }
        q
    }

    pub(crate) fn check(&self) -> HidResult<()> {
        match &lock(&self.subscribers).terminal {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    pub(crate) fn publish(&self, report: HidReport) {
        // Serialize delivery with close and other producers. Wake async tasks
        // only after unlocking because their wake implementations can reenter.
        let mut wakes = Vec::new();
        {
            let mut s = lock(&self.subscribers);
            if s.terminal.is_some() {
                return;
            }
            s.watchers.retain(|w| {
                if let Some(q) = w.upgrade() {
                    wakes.extend(q.enqueue(report.clone()));
                    true
                } else {
                    false
                }
            });
            wakes.extend(self.reads.enqueue(report));
        }
        for w in wakes {
            w.wake();
        }
    }

    pub(crate) fn close(&self, error: HidError) {
        let watchers = {
            let mut s = lock(&self.subscribers);
            if s.terminal.is_some() {
                return;
            }
            s.terminal = Some(error.clone());
            std::mem::take(&mut s.watchers)
        };
        self.reads.close(error.clone());
        for w in watchers.into_iter().filter_map(|w| w.upgrade()) {
            w.close(error.clone());
        }
    }
}
