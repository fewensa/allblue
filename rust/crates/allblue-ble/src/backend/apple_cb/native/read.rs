use crate::BleReadPolicy;
use allblue_core::{Error, ErrorCode, Result};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

pub(super) type Reply = Sender<Result<Vec<u8>>>;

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
    Matching(Vec<u8>),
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
        reply: Reply,
    ) -> Result<Action> {
        if self.pending.contains_key(&i) || self.subscribing.contains(&i) {
            return Err(busy());
        }
        if matches!(&policy, Some(BleReadPolicy::MatchResponsePrefix(prefix)) if prefix.is_empty())
        {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Read reply prefix is empty",
            ));
        }
        let (phase, action) = match (notifying, policy) {
            (false, _) => (Phase::Reading { restore: false }, Action::Read),
            (true, None) => (Phase::Pausing, Action::Notify(false)),
            (true, Some(BleReadPolicy::MatchResponsePrefix(prefix))) => {
                (Phase::Matching(prefix), Action::Read)
            }
            (true, Some(BleReadPolicy::PreserveNotifications)) => {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "CoreBluetooth needs a reply discriminator on a subscribed characteristic",
                ));
            }
        };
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
                phase: Phase::Matching(prefix),
                ..
            }) if value.as_ref().is_ok_and(|bytes| bytes.starts_with(prefix)) => {}
            _ => return Action::Notification(value),
        }
        match self.pending.remove(&i) {
            Some(read) => Action::Complete(read.reply, value),
            None => Action::Notification(value),
        }
    }

    pub fn close(&mut self, error: &Error) {
        for (_, read) in self.pending.drain() {
            let _ = read.reply.send(Err(error.clone()));
        }
        self.subscribing.clear();
    }
}
