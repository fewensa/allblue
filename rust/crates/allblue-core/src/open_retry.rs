use crate::{Error, ErrorCode, Result};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Includes the first attempt. The deadline covers target preparation, attempts and delays.
#[derive(Clone, Copy, Debug)]
pub struct OpenRetry {
    pub max_attempts: u32,
    pub delay: Duration,
    pub timeout: Duration,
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

/// Create before authorization, then pass the same control to the prepared open.
#[derive(Clone)]
pub struct OpenControl(Arc<Inner>);
impl OpenControl {
    pub fn new(retry: Option<OpenRetry>) -> Result<Self> {
        let (deadline, attempts, delay) = match retry {
            None => (None, 1, Duration::ZERO),
            Some(r) => {
                if r.max_attempts == 0 || r.timeout.is_zero() {
                    return Err(Error::new(
                        ErrorCode::InvalidArg,
                        "Positive attempts and timeout required",
                    ));
                }
                let deadline = Instant::now().checked_add(r.timeout).ok_or_else(|| {
                    Error::new(ErrorCode::InvalidArg, "Open deadline out of range")
                })?;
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
    fn budget(&self, state: &State) -> Result<Option<Duration>> {
        if state
            .cancelled
            .is_some_and(|at| self.0.deadline.is_none_or(|d| at < d))
        {
            return Err(Error::cancelled("Open cancelled"));
        }
        self.0
            .deadline
            .map(|d| {
                d.checked_duration_since(Instant::now())
                    .filter(|t| !t.is_zero())
                    .ok_or_else(|| Error::new(ErrorCode::Timeout, "Open deadline expired"))
            })
            .transpose()
    }
    pub fn remaining(&self) -> Result<Option<Duration>> {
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
    fn delay(&self) -> Result<()> {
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
    pub fn run<T: Send + 'static>(
        &self,
        repeatable: bool,
        mut attempt: impl FnMut(Option<Duration>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.remaining()?;
        let result = Arc::new(Mutex::new(None));
        let out = result.clone();
        let control = self.clone();
        crate::spawn_worker(
            Some("allblue-open"),
            Box::new(move || {
                let run = || {
                    for n in 1..=control.0.attempts {
                        let remaining = control.remaining()?;
                        match attempt(remaining) {
                            Err(e)
                                if repeatable
                                    && n < control.0.attempts
                                    && e.is_transient_open() =>
                            {
                                control.delay()?
                            }
                            other => return other,
                        }
                    }
                    unreachable!("at least one attempt")
                };
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                    .unwrap_or_else(|_| {
                        Err(Error::new(ErrorCode::Internal, "Open worker panicked"))
                    });
                let guard = control.lock();
                *out.lock().unwrap_or_else(|p| p.into_inner()) = Some(value);
                drop(guard);
                control.0.changed.notify_all();
            }),
        )
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        let mut guard = self.lock();
        loop {
            let remaining = self.budget(&guard)?;
            if let Some(value) = result.lock().unwrap_or_else(|p| p.into_inner()).take() {
                return value;
            }
            guard = self.wait(guard, remaining);
        }
    }
}
