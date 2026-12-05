use crate::{Error, ErrorCode, Result};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

struct State<T> {
    stopped: bool,
    values: VecDeque<Result<T>>,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
    quit: Condvar,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, value: Result<T>) {
        self.lock().values.push_back(value);
        self.ready.notify_one();
    }
}

/// An initial snapshot followed by changes sampled from the same observation source.
pub struct BleObserver<T> {
    worker: Option<std::thread::JoinHandle<()>>,
    shared: Arc<Shared<T>>,
    // Serialize next() waits so each timeout starts once it can receive an event.
    reader: Mutex<()>,
}

impl<T: Send + Clone + PartialEq + 'static> BleObserver<T> {
    pub fn new(
        interval: Duration,
        sample: impl Fn() -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let mut last = sample()?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                stopped: false,
                values: VecDeque::from([Ok(last.clone())]),
            }),
            ready: Condvar::new(),
            quit: Condvar::new(),
        });
        let observation = shared.clone();
        let worker = crate::spawn_worker(
            Some("ble-observer"),
            Box::new(move || loop {
                let (state, _) = observation
                    .quit
                    .wait_timeout_while(observation.lock(), interval, |s| !s.stopped)
                    .unwrap_or_else(|e| e.into_inner());
                if state.stopped {
                    return;
                }
                drop(state);
                match sample() {
                    Ok(value) if value != last => {
                        last = value.clone();
                        observation.send(Ok(value));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        observation.send(Err(error));
                        return;
                    }
                }
            }),
        )
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Self {
            worker: Some(worker),
            shared,
            reader: Mutex::new(()),
        })
    }

    pub fn next(&self, timeout: Duration) -> Result<T> {
        if self.shared.lock().stopped {
            return Err(cancelled());
        }
        let _reader = self.reader.lock().unwrap_or_else(|e| e.into_inner());
        let (mut state, _) = self
            .shared
            .ready
            .wait_timeout_while(self.shared.lock(), timeout, |s| {
                !s.stopped && s.values.is_empty()
            })
            .unwrap_or_else(|e| e.into_inner());
        if state.stopped {
            return Err(cancelled());
        }
        state
            .values
            .pop_front()
            .unwrap_or_else(|| Err(Error::timeout()))
    }
}

fn cancelled() -> Error {
    Error::cancelled("BLE observation cancelled")
}

impl<T> BleObserver<T> {
    pub fn cancel(&self) {
        let mut state = self.shared.lock();
        if !state.stopped {
            state.stopped = true;
            self.shared.ready.notify_one();
            self.shared.quit.notify_all();
        }
    }
}

impl<T> Drop for BleObserver<T> {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}
