#![allow(clippy::unwrap_used)] // Fail immediately on unexpected fixture synchronization errors.

use allblue_hid::{
    ALLBlueHidDevice, HidError, HidErrorCode, HidOutputCapabilities, HidOutputControl, HidResult,
    HidTransport, HidWriteConfirmation,
};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct Controlled {
    written: Mutex<Vec<(u8, Vec<u8>)>>,
    dispatched: mpsc::Sender<()>,
}
impl HidTransport for Controlled {
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        self.written.lock().unwrap().push((id, data.to_vec()));
        Ok(data.len())
    }
    fn output_capabilities(&self) -> HidOutputCapabilities {
        HidOutputCapabilities {
            confirmation: HidWriteConfirmation::OsAccepted,
            observes_submission: true,
        }
    }
    fn output_tracked(
        &self,
        id: u8,
        data: &[u8],
        op: &mut HidOutputControl<'_>,
    ) -> HidResult<usize> {
        op.attempting()?;
        self.output(id, data)?;
        op.submitted();
        if id == 24 {
            self.dispatched.send(()).unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while !op.is_cancelled() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            op.confirm_prefix(1);
            op.check()?;
        }
        Ok(data.len())
    }
    fn send_feature(&self, _: u8, _: &[u8]) -> HidResult<()> {
        Ok(())
    }
    fn get_feature(&self, _: u8, _: &mut [u8]) -> HidResult<usize> {
        Ok(0)
    }
}

#[test]
fn active_queued_and_future_reports_use_distinct_cutoffs() -> HidResult<()> {
    let (dispatch, active) = mpsc::channel();
    let driver = Arc::new(Controlled {
        written: Mutex::default(),
        dispatched: dispatch,
    });
    let (device, input) = ALLBlueHidDevice::open_custom(driver.clone());
    let pending = device.prepare_output_write();
    let delayed = device.prepare_output_write();
    let active_write = std::thread::spawn(move || pending.execute(24, b"old", None));
    active.recv_timeout(Duration::from_secs(2)).unwrap();
    let queued = device.prepare_output_write();
    let queued_write = std::thread::spawn(move || queued.execute(9, b"queued", None));
    device.cancel_writes();
    let report = active_write.join().unwrap();
    assert_eq!(report.error.map(|e| e.code), Some(HidErrorCode::Cancelled));
    assert_eq!(
        (
            report.confirmed_bytes,
            report.submitted_unknown_bytes,
            report.unsubmitted_bytes
        ),
        (1, Some(2), 0)
    );
    for (report, len) in [
        (queued_write.join().unwrap(), 6),
        (delayed.execute(8, b"delayed", None), 7),
    ] {
        assert_eq!(report.error.map(|e| e.code), Some(HidErrorCode::Cancelled));
        assert_eq!(
            (
                report.confirmed_bytes,
                report.submitted_unknown_bytes,
                report.unsubmitted_bytes
            ),
            (0, Some(0), len)
        );
    }
    let notified = std::sync::atomic::AtomicBool::new(false);
    let fresh = device.write_output_report_with(
        0,
        b"new",
        Some(&|| {
            assert!(!notified.swap(true, std::sync::atomic::Ordering::SeqCst));
        }),
    );
    assert!(fresh.error.is_none() && notified.into_inner());
    assert_eq!(fresh.confirmed_bytes, 3);
    assert_eq!(
        *driver.written.lock().unwrap(),
        [(24, b"old".to_vec()), (0, b"new".to_vec())]
    );
    input.input(7, b"r")?;
    let mut byte = [0];
    assert_eq!(
        device.read_input_report(&mut byte, Some(Duration::ZERO))?,
        (7, 1)
    );
    device.send_feature_report(3, b"feature")?;
    let abandoned = device.prepare_output_write();
    device.close()?;
    assert!(matches!(
        abandoned.execute(1, b"after close", None).error,
        Some(HidError {
            code: HidErrorCode::Disconnected,
            ..
        })
    ));
    Ok(())
}
