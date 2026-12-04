use allblue_core::{DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink, Result};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;
use windows::{
    core::RuntimeType,
    Foundation::{AsyncOperationCompletedHandler, IAsyncOperation},
};

pub(super) fn io(e: windows::core::Error) -> Error {
    Error::new(
        if e.code().0 as u32 == 0x80070005 {
            ErrorCode::Permission
        } else {
            ErrorCode::Io
        },
        e.to_string(),
    )
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn disconnected() -> Error {
    Error::new(ErrorCode::Disconnected, "Bluetooth link is closed")
}

#[derive(Default)]
struct State {
    closed: bool,
    sink: Option<Arc<dyn InboundSink>>,
}

#[derive(Default)]
pub(super) struct Link {
    state: Mutex<State>,
    changed: Condvar,
}
impl Link {
    pub fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let mut state = lock(&self.state);
        if state.closed {
            return Err(disconnected());
        }
        state.sink = Some(sink);
        Ok(())
    }
    pub fn disconnect(&self, kind: DisconnectKind) {
        let sink = {
            let mut s = lock(&self.state);
            s.closed = true;
            self.changed.notify_all();
            s.sink.take()
        };
        if let Some(s) = sink {
            s.disconnect(DisconnectReason::new(kind));
        }
    }
    pub fn open(&self) -> bool {
        !lock(&self.state).closed
    }
    pub fn wait<T: RuntimeType + 'static>(
        self: &Arc<Self>,
        op: windows::core::Result<IAsyncOperation<T>>,
        deadline: Option<Instant>,
    ) -> Result<T> {
        self.wait_operation(op, deadline, None)
    }

    pub fn write<T: RuntimeType + 'static>(
        self: &Arc<Self>,
        control: &crate::write_interrupt::Interrupt,
        submit: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<T> {
        if !self.open() {
            return Err(disconnected());
        }
        control.check()?;
        let op = submit().map_err(io)?;
        submitted();
        self.wait_operation(Ok(op), None, Some(control))
    }

    fn wait_operation<T: RuntimeType + 'static>(
        self: &Arc<Self>,
        op: windows::core::Result<IAsyncOperation<T>>,
        deadline: Option<Instant>,
        control: Option<&crate::write_interrupt::Interrupt>,
    ) -> Result<T> {
        let op = op.map_err(io)?;
        let done = Arc::new(OnceLock::new());
        let handler = self.completion_handler(done.clone());
        if let Err(e) = op.SetCompleted(&handler).map_err(io) {
            if control.is_some() {
                let _ = op.Cancel();
                return Err(e.with_delivery_unknown());
            }
            return Err(e);
        }

        let outcome = self.wait_completion(&done, deadline, control);
        if let Err(e) = outcome {
            let _ = op.Cancel();
            return Err(if control.is_some() {
                e.with_delivery_unknown()
            } else {
                e
            });
        }
        op.GetResults().map_err(|e| {
            let e = io(e);
            if control.is_some() {
                e.with_delivery_unknown()
            } else {
                e
            }
        })
    }

    fn completion_handler<T: RuntimeType + 'static>(
        self: &Arc<Self>,
        done: Arc<OnceLock<Instant>>,
    ) -> AsyncOperationCompletedHandler<T> {
        let link = self.clone();
        AsyncOperationCompletedHandler::new(move |_, _| {
            let _ = done.set(Instant::now());
            let _guard = lock(&link.state);
            link.changed.notify_all();
            Ok(())
        })
    }

    fn wait_completion(
        &self,
        done: &OnceLock<Instant>,
        deadline: Option<Instant>,
        control: Option<&crate::write_interrupt::Interrupt>,
    ) -> Result<()> {
        let mut state = lock(&self.state);
        loop {
            if state.closed {
                break Err(disconnected());
            }
            if let Some(&at) = done.get() {
                break control.map_or(Ok(()), |control| control.check_at(at));
            }
            let remaining = match control {
                Some(control) => match control.check() {
                    Ok(()) => Some(control.wait_slice()),
                    Err(e) => break Err(e),
                },
                None => deadline.map(|end| end.saturating_duration_since(Instant::now())),
            };
            state = match remaining {
                Some(time) if time.is_zero() && control.is_none() => {
                    break Err(Error::new(
                        ErrorCode::Timeout,
                        "Bluetooth operation timed out",
                    ));
                }
                Some(time) => {
                    self.changed
                        .wait_timeout(state, time)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => self.changed.wait(state).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }
}

#[cfg(test)]
#[path = "wait_tests.rs"]
mod tests;
