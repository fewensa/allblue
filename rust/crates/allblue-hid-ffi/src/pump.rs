use allblue_hid::{HidErrorCode, HidResult};
use futures_core::Stream;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Signal(Thread);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

#[derive(Default)]
pub(crate) struct Control {
    started: AtomicBool,
    stopped: AtomicBool,
    finished: Mutex<bool>,
    done: Condvar,
}
impl Control {
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub(crate) struct Pump {
    control: Arc<Control>,
    worker: Thread,
}
struct Completion(Arc<Control>);
impl Drop for Completion {
    fn drop(&mut self) {
        *lock(&self.0.finished) = true;
        self.0.done.notify_all();
    }
}

impl Pump {
    pub fn spawn<S>(
        mut stream: S,
        mut deliver: impl FnMut(Option<S::Item>, &Control) + Send + 'static,
    ) -> HidResult<Self>
    where
        S: Stream + Send + Unpin + 'static,
    {
        let control = Arc::new(Control::default());
        let state = control.clone();
        let join = thread::Builder::new()
            .name("allblue-hid-watch".into())
            .spawn(move || {
                let _completion = Completion(state.clone());
                let waker = Waker::from(Arc::new(Signal(thread::current())));
                let mut cx = Context::from_waker(&waker);
                while !state.stopped() {
                    if !state.started.load(Ordering::Acquire) {
                        thread::park();
                        continue;
                    }
                    match Pin::new(&mut stream).poll_next(&mut cx) {
                        Poll::Ready(value) => {
                            let terminal = value.is_none();
                            deliver(value, &state);
                            if terminal {
                                break;
                            }
                        }
                        Poll::Pending => thread::park(),
                    }
                }
            })?;
        Ok(Self {
            control,
            worker: join.thread().clone(),
        })
    }
    pub fn start(&self) {
        self.control.started.store(true, Ordering::Release);
        self.worker.unpark();
    }
    pub fn disable(&self) {
        self.control.stopped.store(true, Ordering::Release);
        self.worker.unpark();
    }
    pub fn is_current(&self) -> bool {
        self.worker.id() == thread::current().id()
    }
    pub fn finished(&self) -> bool {
        *lock(&self.control.finished)
    }
    pub fn drain(&self) {
        if !self.is_current() {
            drop(
                self.control
                    .done
                    .wait_while(lock(&self.control.finished), |done| !*done)
                    .unwrap_or_else(|e| e.into_inner()),
            );
        }
    }
    pub fn stop(&self) {
        self.disable();
        self.drain();
    }
}

pub(crate) struct Pending<T> {
    state: Mutex<(VecDeque<T>, bool)>,
    capacity: usize,
}
impl<T> Pending<T> {
    pub fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            capacity: if capacity == 0 { 256 } else { capacity },
        })
    }
    pub fn push(&self, item: Option<T>) {
        let mut state = lock(&self.state);
        if let Some(item) = item {
            if state.0.len() == self.capacity {
                state.0.pop_front();
            }
            state.0.push_back(item);
        } else {
            state.1 = true;
        }
    }
    pub fn take<R>(&self, inspect: impl FnOnce(&T) -> HidResult<R>) -> HidResult<Option<R>> {
        let mut state = lock(&self.state);
        if let Some(item) = state.0.front() {
            let value = inspect(item)?;
            state.0.pop_front();
            Ok(Some(value))
        } else if state.1 {
            Err(crate::boundary::error(
                HidErrorCode::Disconnected,
                "HID watcher closed",
            ))
        } else {
            Ok(None)
        }
    }
}
