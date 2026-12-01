use allblue_core::{ConnectionState, Error, ErrorCode, InboundSink, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex, MutexGuard,
};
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
    pub fn disconnect(&self) {
        let sink = {
            let mut s = lock(&self.state);
            s.closed = true;
            self.changed.notify_all();
            s.sink.take()
        };
        if let Some(s) = sink {
            s.notify_state_changed(ConnectionState::Disconnected);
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
        let op = op.map_err(io)?;
        let done = Arc::new(AtomicBool::new(false));
        let completed = done.clone();
        let link = self.clone();
        op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            let _guard = lock(&link.state);
            completed.store(true, Ordering::Relaxed);
            link.changed.notify_all();
            Ok(())
        }))
        .map_err(io)?;
        let pending = |s: &mut State| !s.closed && !done.load(Ordering::Relaxed);
        let state = lock(&self.state);
        let state = match deadline {
            Some(end) => {
                self.changed
                    .wait_timeout_while(
                        state,
                        end.saturating_duration_since(Instant::now()),
                        pending,
                    )
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
            None => self
                .changed
                .wait_while(state, pending)
                .unwrap_or_else(|e| e.into_inner()),
        };
        let error = if state.closed {
            Some(disconnected())
        } else if !done.load(Ordering::Relaxed) {
            Some(Error::new(
                ErrorCode::Timeout,
                "Bluetooth operation timed out",
            ))
        } else {
            None
        };
        drop(state);
        if let Some(e) = error {
            let _ = op.Cancel();
            return Err(e);
        }
        op.GetResults().map_err(io)
    }
}
