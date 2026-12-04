use crate::{AtomicStateCell, ConnectionState, Error, Result, WriteCancellation, WriteControl};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::{self, ThreadId};

// Ownership spans one message. The mutex only protects admission, so a driver
// can synchronously publish a callback which writes on the same thread.
#[derive(Default)]
pub(super) struct WriteGate {
    owner: Mutex<Option<ThreadId>>,
    changed: Condvar,
}

pub(super) struct WriteTurn<'a>(Option<&'a WriteGate>);

impl Drop for WriteTurn<'_> {
    fn drop(&mut self) {
        if let Some(gate) = self.0 {
            *gate.owner.lock().unwrap_or_else(PoisonError::into_inner) = None;
            gate.changed.notify_all();
        }
    }
}

impl WriteGate {
    pub(super) fn enter(
        &self,
        state: &AtomicStateCell,
        control: Option<&WriteControl>,
        cancellation: &WriteCancellation,
    ) -> Result<WriteTurn<'_>> {
        let id = thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if matches!(
                state.load(),
                ConnectionState::Disconnecting | ConnectionState::Disconnected
            ) {
                return Err(Error::disconnected());
            }
            cancellation.check()?;
            if let Some(control) = control {
                control.check()?;
            }
            match *owner {
                Some(active) if active == id => return Ok(WriteTurn(None)),
                None => {
                    *owner = Some(id);
                    return Ok(WriteTurn(Some(self)));
                }
                _ => {
                    owner = if let Some(control) = control {
                        self.changed
                            .wait_timeout(owner, control.wait_slice())
                            .unwrap_or_else(PoisonError::into_inner)
                            .0
                    } else {
                        self.changed
                            .wait(owner)
                            .unwrap_or_else(PoisonError::into_inner)
                    };
                }
            }
        }
    }

    pub(super) fn wake(&self) {
        // Pair the state transition with the check-and-wait in enter.
        let _owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        self.changed.notify_all();
    }
}
