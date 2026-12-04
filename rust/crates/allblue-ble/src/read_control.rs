use allblue_core::{Error, ErrorCode, Result};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
#[cfg(any(test, target_vendor = "apple"))]
use std::time::Duration;
use std::time::Instant;

/// Absolute deadline and cancellation for one GATT read. Clones refer to the same read.
#[derive(Clone, Debug)]
pub struct BleReadControl(Arc<ReadState>);

#[derive(Debug)]
struct ReadState {
    deadline: Instant,
    phase: Mutex<Phase>,
    changed: Condvar,
}

#[derive(Debug)]
enum Phase {
    New,
    #[cfg(any(test, target_vendor = "apple"))]
    Queued,
    #[cfg(any(test, target_vendor = "apple"))]
    Submitted,
    Done(#[cfg_attr(not(any(test, target_vendor = "apple")), allow(dead_code))] Result<Vec<u8>>),
}

#[cfg(any(test, target_vendor = "apple"))]
fn stopped() -> Error {
    Error::new(ErrorCode::Busy, "Read control is already in use")
}

impl BleReadControl {
    pub fn new(deadline: Instant) -> Self {
        Self(Arc::new(ReadState {
            deadline,
            phase: Mutex::new(Phase::New),
            changed: Condvar::new(),
        }))
    }

    pub fn deadline(&self) -> Instant {
        self.0.deadline
    }

    /// Cancel this read and wake its waiter. A submitted native request may
    /// retain its callback slot until the backend can identify its reply.
    pub fn cancel(&self) {
        self.finish(Err(Error::cancelled("GATT read cancelled")));
    }

    fn lock(&self) -> MutexGuard<'_, Phase> {
        self.0.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub(crate) fn queue(&self) -> Result<()> {
        let mut phase = self.lock();
        self.expire(&mut phase);
        match &*phase {
            Phase::New => {
                *phase = Phase::Queued;
                Ok(())
            }
            Phase::Done(Err(error)) => Err(error.clone()),
            _ => Err(stopped()),
        }
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub(crate) fn submit(&self) -> Result<()> {
        let mut phase = self.lock();
        self.expire(&mut phase);
        match &*phase {
            Phase::Queued => {
                *phase = Phase::Submitted;
                Ok(())
            }
            Phase::Done(Err(error)) => Err(error.clone()),
            _ => Err(stopped()),
        }
    }

    fn finish(&self, result: Result<Vec<u8>>) {
        let mut phase = self.lock();
        self.expire(&mut phase);
        if !matches!(*phase, Phase::Done(_)) {
            *phase = Phase::Done(result);
            self.0.changed.notify_all();
        }
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub(crate) fn complete(&self, result: Result<Vec<u8>>) {
        self.finish(result);
    }

    fn expire(&self, phase: &mut Phase) {
        if !matches!(phase, Phase::Done(_)) && Instant::now() >= self.0.deadline {
            *phase = Phase::Done(Err(Error::timeout()));
            self.0.changed.notify_all();
        }
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub(crate) fn wait(&self, slice: Duration) -> Result<Option<Vec<u8>>> {
        let started = Instant::now();
        let mut phase = self.lock();
        loop {
            self.expire(&mut phase);
            if let Phase::Done(result) = &*phase {
                return result.clone().map(Some);
            }
            let remaining = slice.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Ok(None);
            }
            let remaining =
                remaining.min(self.0.deadline.saturating_duration_since(Instant::now()));
            phase = self
                .0
                .changed
                .wait_timeout(phase, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A byte pattern that uniquely identifies a protocol's read reply.
///
/// Use it only when the device protocol guarantees that one reply matches
/// and no application notification can match. Matching runs on owned bytes
/// without invoking application code on the native delegate queue.
#[derive(Clone, Debug)]
pub struct BleReadMatcher {
    offset: usize,
    bytes: Vec<u8>,
    end: usize,
    length: Option<usize>,
}

impl BleReadMatcher {
    /// Match a nonempty pattern at the given offset. Supply an exact frame
    /// length when it is also part of the device's reply format.
    pub fn new(offset: usize, bytes: Vec<u8>, length: Option<usize>) -> Result<Self> {
        let end = offset.checked_add(bytes.len());
        let Some(end) = end.filter(|end| !bytes.is_empty() && length.is_none_or(|len| *end <= len))
        else {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid GATT read reply pattern",
            ));
        };
        Ok(Self {
            offset,
            bytes,
            end,
            length,
        })
    }

    /// Apply the same rule used by CoreBluetooth to a captured payload.
    pub fn matches(&self, value: &[u8]) -> bool {
        self.length.is_none_or(|length| value.len() == length)
            && value.get(self.offset..self.end) == Some(self.bytes.as_slice())
    }
}
