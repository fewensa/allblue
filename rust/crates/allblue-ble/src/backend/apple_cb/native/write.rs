use crate::write_interrupt::Interrupt;
use allblue_core::{Error, ErrorCode, Result, WriteControl};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

enum Phase {
    Queued,
    Submitted,
    Done(Result<usize>),
}

pub(super) struct Completion {
    control: Option<Interrupt>,
    handed_off: AtomicBool,
    phase: Mutex<Phase>,
    changed: Condvar,
}

impl Completion {
    pub fn new(control: Option<WriteControl>) -> Self {
        Self::with_interrupt(control.map(Interrupt::Deadline))
    }
    pub fn with_interrupt(control: Option<Interrupt>) -> Self {
        Self {
            handed_off: AtomicBool::new(false),
            control,
            phase: Mutex::new(Phase::Queued),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self, at: Instant) -> Result<()> {
        self.control.as_ref().map_or(Ok(()), |c| c.check_at(at))
    }

    /// The delegate claims submission under the same lock as the caller's wait.
    /// After this boundary, interruption reports uncertain delivery.
    pub fn submit(&self) -> bool {
        let mut phase = self.lock();
        if !matches!(*phase, Phase::Queued) {
            return false;
        }
        match self.check(Instant::now()) {
            Ok(()) => {
                *phase = Phase::Submitted;
                true
            }
            Err(error) => {
                *phase = Phase::Done(Err(error));
                self.changed.notify_all();
                false
            }
        }
    }

    pub fn queued(&self) -> bool {
        let mut phase = self.lock();
        if !matches!(*phase, Phase::Queued) {
            return false;
        }
        if let Err(error) = self.check(Instant::now()) {
            *phase = Phase::Done(Err(error));
            self.changed.notify_all();
            return false;
        }
        true
    }

    pub fn finish(&self, result: Result<usize>) {
        self.finish_at(result, Instant::now());
    }

    pub(super) fn finish_at(&self, result: Result<usize>, at: Instant) {
        let mut phase = self.lock();
        if matches!(*phase, Phase::Done(_)) {
            return;
        }
        let result = if matches!(*phase, Phase::Submitted) && self.control.is_some() {
            // CoreBluetooth errors do not establish that the submitted packet
            // had no side effects on the peripheral.
            let result = if result
                .as_ref()
                .is_err_and(|e| e.code() == ErrorCode::Disconnected)
            {
                result
            } else {
                self.check(at).and(result)
            };
            result.map_err(Error::with_delivery_unknown)
        } else {
            result
        };
        *phase = Phase::Done(result);
        self.changed.notify_all();
    }

    pub fn handed_off(&self) {
        let _phase = self.lock();
        self.handed_off.store(true, Ordering::Release);
        self.changed.notify_all();
    }

    pub fn wait(&self) -> Result<usize> {
        self.wait_tracked(&|| {})
    }

    pub fn wait_tracked(&self, submitted: &(dyn Fn() + Sync)) -> Result<usize> {
        let mut notified = false;
        let mut phase = self.lock();
        loop {
            if !notified && self.handed_off.load(Ordering::Acquire) {
                notified = true;
                drop(phase);
                submitted();
                phase = self.lock();
                continue;
            }
            if let Phase::Done(result) = &*phase {
                return result.clone();
            }
            // The serial delegate has committed to the immediate CoreBluetooth call.
            // Observe its handoff before returning a channel-cutoff report.
            if !notified
                && matches!(self.control, Some(Interrupt::Channel(_)))
                && matches!(*phase, Phase::Submitted)
            {
                phase = self
                    .changed
                    .wait(phase)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            phase = if let Some(control) = &self.control {
                if let Err(error) = control.check() {
                    let error = if matches!(*phase, Phase::Submitted) {
                        error.with_delivery_unknown()
                    } else {
                        error
                    };
                    *phase = Phase::Done(Err(error.clone()));
                    return Err(error);
                }
                self.changed
                    .wait_timeout(phase, control.wait_slice())
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            } else {
                self.changed
                    .wait(phase)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }
    }
}

pub(super) struct Write {
    pub index: usize,
    pub response: bool,
    pub data: Vec<u8>,
    pub completion: Arc<Completion>,
}

#[derive(Default)]
pub(super) struct Writes {
    queued: VecDeque<Write>,
    submitted: HashMap<usize, (Arc<Completion>, usize)>,
}

impl Writes {
    pub fn push(&mut self, write: Write) {
        self.queued.push_back(write);
    }

    pub fn prune(&mut self) {
        self.queued.retain(|write| write.completion.queued());
    }

    pub fn next(&mut self, ready: bool) -> Option<Write> {
        self.prune();
        // Keep writes on each characteristic in order. A held acknowledgement
        // slot or a blocked no-response write must not stall other characteristics.
        let mut seen = HashSet::new();
        let position = self.queued.iter().position(|write| {
            seen.insert(write.index)
                && (write.response || ready)
                && !self.submitted.contains_key(&write.index)
        })?;
        self.queued.remove(position)
    }

    pub fn submitted(&mut self, write: &Write) {
        self.submitted
            .insert(write.index, (write.completion.clone(), write.data.len()));
    }

    pub fn acknowledge(&mut self, index: usize, result: Result<()>) {
        if let Some((completion, size)) = self.submitted.remove(&index) {
            completion.finish(result.map(|()| size));
        }
    }

    pub fn close(&mut self, error: &Error) {
        for write in self.queued.drain(..) {
            write.completion.finish(Err(error.clone()));
        }
        for (_, (completion, _)) in self.submitted.drain() {
            completion.finish(Err(error.clone()));
        }
    }
}
