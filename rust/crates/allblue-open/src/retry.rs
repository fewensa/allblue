use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use std::{fmt, io};

/// Includes the first attempt. The deadline covers target preparation, attempts and delays.
#[derive(Clone, Copy, Debug)]
pub struct OpenRetry {
    pub max_attempts: u32,
    pub delay: Duration,
    pub timeout: Duration,
}

#[derive(Debug)]
pub enum OpenError {
    InvalidPolicy,
    DeadlineOutOfRange,
    Cancelled,
    Timeout,
    WorkerPanicked,
    Spawn(io::Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPolicy => "Positive attempts and timeout required",
            Self::DeadlineOutOfRange => "Open deadline out of range",
            Self::Cancelled => "Open cancelled",
            Self::Timeout => "Open deadline expired",
            Self::WorkerPanicked => "Open worker panicked",
            Self::Spawn(error) => return fmt::Display::fmt(error, f),
        })
    }
}

#[derive(Default)]
struct State {
    cancelled: Option<Instant>,
}

struct Inner {
    deadline: Option<Instant>,
    attempts: u32,
    delay: Duration,
    state: Mutex<State>,
    changed: Condvar,
}

// Keep the platform thread setup shared across typed attempt closures.
#[inline(never)]
fn spawn_retry_worker(work: Box<dyn FnOnce() + Send>) -> io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("allblue-open".into())
        .spawn(work)
}

/// Create before authorization, then pass the same control to the prepared open.
#[derive(Clone)]
pub struct RetryControl(Arc<Inner>);
impl RetryControl {
    pub fn new(retry: Option<OpenRetry>) -> Result<Self, OpenError> {
        let (deadline, attempts, delay) = match retry {
            None => (None, 1, Duration::ZERO),
            Some(r) => {
                if r.max_attempts == 0 || r.timeout.is_zero() {
                    return Err(OpenError::InvalidPolicy);
                }
                let deadline = Instant::now()
                    .checked_add(r.timeout)
                    .ok_or(OpenError::DeadlineOutOfRange)?;
                (Some(deadline), r.max_attempts, r.delay)
            }
        };
        Ok(Self(Arc::new(Inner {
            deadline,
            attempts,
            delay,
            state: Mutex::default(),
            changed: Condvar::new(),
        })))
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn cancel(&self) {
        self.lock().cancelled.get_or_insert_with(Instant::now);
        self.0.changed.notify_all();
    }
    fn budget(&self, state: &State) -> Result<Option<Duration>, OpenError> {
        if state
            .cancelled
            .is_some_and(|at| self.0.deadline.is_none_or(|d| at < d))
        {
            return Err(OpenError::Cancelled);
        }
        self.0
            .deadline
            .map(|d| {
                d.checked_duration_since(Instant::now())
                    .filter(|t| !t.is_zero())
                    .ok_or(OpenError::Timeout)
            })
            .transpose()
    }
    pub fn remaining(&self) -> Result<Option<Duration>, OpenError> {
        self.budget(&self.lock())
    }

    fn wait<'a>(
        &'a self,
        state: MutexGuard<'a, State>,
        timeout: Option<Duration>,
    ) -> MutexGuard<'a, State> {
        match timeout {
            Some(t) => {
                self.0
                    .changed
                    .wait_timeout(state, t)
                    .unwrap_or_else(|p| p.into_inner())
                    .0
            }
            None => self
                .0
                .changed
                .wait(state)
                .unwrap_or_else(|p| p.into_inner()),
        }
    }
    fn delay(&self) -> Result<(), OpenError> {
        let start = Instant::now();
        let mut state = self.lock();
        loop {
            let budget = self.budget(&state)?;
            let delay = self.0.delay.saturating_sub(start.elapsed());
            if delay.is_zero() {
                return Ok(());
            }
            state = self.wait(state, Some(delay.min(budget.unwrap_or(delay))));
        }
    }
    /// Run owned, repeatable attempts on a worker. Cancellation never re-enters
    /// an in-flight attempt. A success after the caller leaves is dropped there.
    /// An attempt can mark an error retryable after releasing partial resources.
    pub fn run<T: Send + 'static, E: Send + 'static>(
        &self,
        map_error: fn(OpenError) -> E,
        mut attempt: impl FnMut(Option<Duration>) -> Result<T, (E, bool)> + Send + 'static,
    ) -> Result<T, E> {
        self.remaining().map_err(map_error)?;
        let result = Arc::new(Mutex::new(None));
        let out = result.clone();
        let control = self.clone();
        spawn_retry_worker(Box::new(move || {
            let run = || {
                for n in 1..=control.0.attempts {
                    let remaining = control.remaining().map_err(map_error)?;
                    match attempt(remaining) {
                        Err((_, true)) if n < control.0.attempts => {
                            control.delay().map_err(map_error)?
                        }
                        Err((error, _)) => return Err(error),
                        Ok(value) => return Ok(value),
                    }
                }
                unreachable!("at least one attempt")
            };
            let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Err(map_error(OpenError::WorkerPanicked)));
            let guard = control.lock();
            *out.lock().unwrap_or_else(|p| p.into_inner()) = Some(value);
            drop(guard);
            control.0.changed.notify_all();
        }))
        .map_err(|error| map_error(OpenError::Spawn(error)))?;
        let mut guard = self.lock();
        loop {
            let remaining = self.budget(&guard).map_err(map_error)?;
            if let Some(value) = result.lock().unwrap_or_else(|p| p.into_inner()).take() {
                return value;
            }
            guard = self.wait(guard, remaining);
        }
    }
}
