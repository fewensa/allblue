use crate::{BleReadControl, BleReadMatcher, BleReadPolicy};
use allblue_core::{Error, ErrorCode, Result};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

#[derive(Debug)]
pub(super) enum Reply {
    Legacy(Sender<Result<Vec<u8>>>),
    Controlled(BleReadControl),
}

impl Reply {
    pub fn complete(self, value: Result<Vec<u8>>) {
        match self {
            Self::Legacy(sender) => {
                let _ = sender.send(value);
            }
            Self::Controlled(control) => control.complete(value),
        }
    }
}

// All transitions take place on the peripheral's serial delegate queue. Keep each
// native slot until its reply drains, even when the caller drops the receiver.
#[derive(Default)]
pub(super) struct Reads {
    pending: HashMap<usize, Read>,
    subscribing: HashSet<usize>,
}

struct Read {
    reply: Reply,
    phase: Phase,
}

enum Phase {
    Pausing,
    Reading { restore: bool },
    Matching(BleReadMatcher),
    Restoring(Result<Vec<u8>>),
}

#[derive(Debug)]
pub(super) enum Action {
    Notify(bool),
    Read,
    Complete(Reply, Result<Vec<u8>>),
    Notification(Result<Vec<u8>>),
    Subscription(Result<()>),
}

fn busy() -> Error {
    Error::new(ErrorCode::Busy, "Characteristic operation is pending")
}

impl Reads {
    pub fn begin_subscription(&mut self, i: usize) -> Result<()> {
        if self.pending.contains_key(&i) || !self.subscribing.insert(i) {
            return Err(busy());
        }
        Ok(())
    }

    pub fn begin(
        &mut self,
        i: usize,
        notifying: bool,
        policy: Option<BleReadPolicy>,
        reply: Sender<Result<Vec<u8>>>,
    ) -> Result<Action> {
        let legacy = policy.is_none();
        let matcher = match policy {
            Some(BleReadPolicy::MatchResponsePrefix(prefix)) => {
                Some(BleReadMatcher::new(0, prefix, None)?)
            }
            _ => None,
        };
        self.start(i, notifying, legacy, matcher, Reply::Legacy(reply))
    }

    pub fn begin_controlled(
        &mut self,
        i: usize,
        notifying: bool,
        matcher: Option<BleReadMatcher>,
        control: BleReadControl,
    ) -> Result<Action> {
        self.start(i, notifying, false, matcher, Reply::Controlled(control))
    }

    fn start(
        &mut self,
        i: usize,
        notifying: bool,
        legacy: bool,
        matcher: Option<BleReadMatcher>,
        reply: Reply,
    ) -> Result<Action> {
        if self.pending.contains_key(&i) || self.subscribing.contains(&i) {
            return Err(busy());
        }
        let (phase, action) = match (notifying, legacy, matcher) {
            (false, _, _) => (Phase::Reading { restore: false }, Action::Read),
            (true, true, _) => (Phase::Pausing, Action::Notify(false)),
            (true, false, Some(matcher)) => (Phase::Matching(matcher), Action::Read),
            (true, false, None) => {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "CoreBluetooth needs a reply discriminator on a subscribed characteristic",
                ));
            }
        };
        if let Reply::Controlled(control) = &reply {
            // Reserve the callback slot immediately before the native call.
            // Cancellation after this boundary must keep the slot for the callback.
            control.submit()?;
        }
        self.pending.insert(i, Read { reply, phase });
        Ok(action)
    }

    pub fn subscription(
        &mut self,
        i: usize,
        notifying: bool,
        result: Result<()>,
    ) -> Option<Action> {
        let expected = !matches!(self.pending.get(&i).map(|p| &p.phase), Some(Phase::Pausing));
        let result = result.and_then(|()| {
            if notifying == expected {
                Ok(())
            } else {
                Err(Error::new(ErrorCode::Io, "Unexpected notification state"))
            }
        });
        if self.subscribing.remove(&i) {
            return Some(Action::Subscription(result));
        }
        let read = self.pending.get_mut(&i)?;
        match read.phase {
            Phase::Pausing if result.is_ok() => {
                read.phase = Phase::Reading { restore: true };
                Some(Action::Read)
            }
            Phase::Pausing | Phase::Restoring(_) => {
                let read = self.pending.remove(&i)?;
                let value = match read.phase {
                    Phase::Restoring(value) => result.and(value),
                    _ => result.map(|()| Vec::new()),
                };
                Some(Action::Complete(read.reply, value))
            }
            _ => None,
        }
    }

    pub fn value(&mut self, i: usize, value: Result<Vec<u8>>) -> Action {
        match self.pending.get_mut(&i) {
            Some(Read {
                phase: Phase::Reading { restore },
                ..
            }) if *restore => {
                if let Some(read) = self.pending.get_mut(&i) {
                    read.phase = Phase::Restoring(value);
                }
                return Action::Notify(true);
            }
            Some(Read {
                phase: Phase::Reading { .. },
                ..
            }) => {}
            Some(Read {
                phase: Phase::Matching(matcher),
                ..
            }) if value.as_ref().is_ok_and(|bytes| matcher.matches(bytes)) => {}
            _ => return Action::Notification(value),
        }
        match self.pending.remove(&i) {
            Some(read) => Action::Complete(read.reply, value),
            None => Action::Notification(value),
        }
    }

    pub fn close(&mut self, error: &Error) {
        for (_, read) in self.pending.drain() {
            read.reply.complete(Err(error.clone()));
        }
        self.subscribing.clear();
    }
}
