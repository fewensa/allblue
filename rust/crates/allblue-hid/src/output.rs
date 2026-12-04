use crate::report_queue::lock;
use crate::{ALLBlueHidDevice, HidError, HidErrorCode, HidResult};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum HidWriteConfirmation {
    #[default]
    DriverAccepted = 0,
    OsAccepted = 1,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct HidOutputCapabilities {
    pub confirmation: HidWriteConfirmation,
    pub observes_submission: bool,
}

#[derive(Debug)]
pub struct HidWriteReport {
    pub confirmation: HidWriteConfirmation,
    pub confirmed_bytes: usize,
    pub submitted_unknown_bytes: Option<usize>,
    pub unsubmitted_bytes: usize,
    pub observes_submission: bool,
    pub error: Option<HidError>,
}

#[derive(Default)]
struct Generation {
    flag: AtomicBool,
    #[cfg(target_os = "android")]
    wake: AndroidWake,
}

#[cfg(target_os = "android")]
struct AndroidWake(async_channel::Sender<()>, async_channel::Receiver<()>);
#[cfg(target_os = "android")]
impl Default for AndroidWake {
    fn default() -> Self {
        let (send, receive) = async_channel::bounded(1);
        Self(send, receive)
    }
}

/// Per-report control. An output operation never splits or retries a partially
/// accepted report. Counts exclude its selector and platform padding.
pub struct HidOutputControl<'a> {
    generation: &'a Generation,
    confirmed: usize,
    submitted: bool,
    attempted: bool,
    callback: Option<&'a (dyn Fn() + Sync)>,
}

impl<'a> HidOutputControl<'a> {
    pub fn is_cancelled(&self) -> bool {
        self.generation.flag.load(Ordering::Acquire)
    }
    #[cfg(windows)]
    pub(crate) fn cancel_flag(&self) -> &'a AtomicBool {
        &self.generation.flag
    }
    #[cfg(target_os = "android")]
    pub(crate) async fn wait_cancelled(&self) {
        let _ = self.generation.wake.1.recv().await;
    }
    /// Record the host-confirmed payload prefix even when its terminal status is an error.
    pub fn confirm_prefix(&mut self, n: usize) {
        self.confirmed = n;
    }
    pub fn check(&self) -> HidResult<()> {
        if self.is_cancelled() {
            Err(cancelled())
        } else {
            Ok(())
        }
    }
    /// Call immediately before a host operation whose delivery on failure is unknown.
    pub fn attempting(&mut self) -> HidResult<()> {
        self.check()?;
        self.attempted = true;
        Ok(())
    }
    /// The entire discrete report has crossed the host submission boundary.
    pub fn submitted(&mut self) {
        if !self.submitted {
            self.submitted = true;
            if let Some(callback) = self.callback {
                callback();
            }
        }
    }
}

fn cancelled() -> HidError {
    HidError::new(HidErrorCode::Cancelled, "HID output writes cancelled")
}

#[derive(Default)]
struct State {
    generation: Arc<Generation>,
    busy: bool,
    closed: bool,
}
#[derive(Default)]
pub(crate) struct OutputQueue {
    state: Mutex<State>,
    wake: Condvar,
}
impl OutputQueue {
    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        self.wake.notify_all();
    }
    pub(crate) fn cancel(&self) {
        let mut state = lock(&self.state);
        state.generation.flag.store(true, Ordering::Release);
        #[cfg(target_os = "android")]
        state.generation.wake.0.close();
        state.generation = Arc::default();
        self.wake.notify_all();
    }
    fn acquire(&self, generation: &AtomicBool) -> HidResult<Permit<'_>> {
        let state = lock(&self.state);
        let mut state = self
            .wake
            .wait_while(state, |s| {
                s.busy && !s.closed && !generation.load(Ordering::Acquire)
            })
            .unwrap_or_else(|e| e.into_inner());
        if generation.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        if state.closed {
            return Err(HidError::disconnected());
        }
        state.busy = true;
        Ok(Permit(self))
    }
}
struct Permit<'a>(&'a OutputQueue);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).busy = false;
        self.0.wake.notify_all();
    }
}

pub struct HidPreparedWrite {
    device: ALLBlueHidDevice,
    generation: Arc<Generation>,
}

impl ALLBlueHidDevice {
    pub fn prepare_output_write(&self) -> HidPreparedWrite {
        HidPreparedWrite {
            device: self.clone(),
            generation: lock(&self.0.writes.state).generation.clone(),
        }
    }
    pub fn cancel_writes(&self) {
        self.0.writes.cancel();
    }

    pub fn write_output_report_with(
        &self,
        id: u8,
        data: &[u8],
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> HidWriteReport {
        self.prepare_output_write().execute(id, data, submitted)
    }
}

impl HidPreparedWrite {
    pub fn execute(
        self,
        id: u8,
        data: &[u8],
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> HidWriteReport {
        self.run(id, data, submitted, true)
    }
    pub(crate) fn run(
        self,
        id: u8,
        data: &[u8],
        submitted: Option<&(dyn Fn() + Sync)>,
        strict: bool,
    ) -> HidWriteReport {
        let mut report = HidWriteReport {
            confirmation: HidWriteConfirmation::DriverAccepted,
            confirmed_bytes: 0,
            submitted_unknown_bytes: Some(0),
            unsubmitted_bytes: data.len(),
            observes_submission: false,
            error: None,
        };
        let result = (|| {
            let transport = self.device.transport()?;
            let caps = transport.output_capabilities();
            report.confirmation = caps.confirmation;
            report.observes_submission = caps.observes_submission;
            let _permit = self.device.0.writes.acquire(&self.generation.flag)?;
            let mut op = HidOutputControl {
                generation: &self.generation,
                confirmed: 0,
                attempted: false,
                submitted: false,
                callback: submitted.filter(|_| caps.observes_submission),
            };
            op.check()?;
            let result = transport.output_tracked(id, data, &mut op);
            match result {
                Ok(n) if n <= data.len() => {
                    report.confirmed_bytes = n;
                    report.unsubmitted_bytes = data.len() - n;
                    op.check()?;
                    if n != data.len()
                        && (strict || caps.confirmation == HidWriteConfirmation::OsAccepted)
                    {
                        return Err(HidError::new(HidErrorCode::Io, "Short HID output report"));
                    }
                    Ok(())
                }
                other => {
                    report.confirmed_bytes = op.confirmed.min(data.len());
                    report.unsubmitted_bytes = data.len() - report.confirmed_bytes;
                    if op.submitted || op.attempted {
                        report.unsubmitted_bytes = 0;
                        report.submitted_unknown_bytes =
                            op.submitted.then_some(data.len() - report.confirmed_bytes);
                    }
                    op.check()?;
                    other.and_then(|_| {
                        Err(HidError::new(HidErrorCode::Io, "Invalid HID output count"))
                    })
                }
            }
        })();
        report.error = result.err();
        report
    }
}
