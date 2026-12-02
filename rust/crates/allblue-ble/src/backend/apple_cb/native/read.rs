use allblue_core::{Error, ErrorCode, Result};
use std::collections::HashMap;

// CoreBluetooth does not tag didUpdateValue as a read reply or a notification.
// All transitions below take place on the peripheral's serial delegate queue.
#[derive(Default)]
pub(super) struct Reads(HashMap<usize, Phase>);

enum Phase {
    Pausing,
    Reading { restore: bool },
    Restoring(Result<Vec<u8>>),
}

pub(super) enum Action {
    Notify(bool),
    Read,
    Complete(Result<Vec<u8>>),
    Notification(Result<Vec<u8>>),
    Subscription(Result<()>),
}

impl Reads {
    pub fn begin(&mut self, i: usize, notifying: bool) -> Action {
        if notifying {
            self.0.insert(i, Phase::Pausing);
            Action::Notify(false)
        } else {
            self.0.insert(i, Phase::Reading { restore: false });
            Action::Read
        }
    }

    pub fn subscription(&mut self, i: usize, notifying: bool, result: Result<()>) -> Action {
        let expected = !matches!(self.0.get(&i), Some(Phase::Pausing));
        let result = result.and_then(|()| {
            if notifying == expected {
                Ok(())
            } else {
                Err(Error::new(ErrorCode::Io, "Unexpected notification state"))
            }
        });
        match self.0.remove(&i) {
            Some(Phase::Pausing) => match result {
                Ok(()) => {
                    self.0.insert(i, Phase::Reading { restore: true });
                    Action::Read
                }
                Err(e) => Action::Complete(Err(e)),
            },
            Some(Phase::Restoring(value)) => Action::Complete(result.and(value)),
            phase => {
                if let Some(phase) = phase {
                    self.0.insert(i, phase);
                }
                Action::Subscription(result)
            }
        }
    }

    pub fn value(&mut self, i: usize, value: Result<Vec<u8>>) -> Action {
        match self.0.get(&i) {
            Some(Phase::Reading { restore: true }) => {
                self.0.insert(i, Phase::Restoring(value));
                Action::Notify(true)
            }
            Some(Phase::Reading { restore: false }) => {
                self.0.remove(&i);
                Action::Complete(value)
            }
            _ => Action::Notification(value),
        }
    }
}
