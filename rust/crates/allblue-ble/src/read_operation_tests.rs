use crate::{BleReadControl, BleReadOperation};
use allblue_core::{ErrorCode, Result};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[test]
fn read_control_wakes_waiter_and_keeps_cancellation_after_completion() -> Result<()> {
    let limit = Duration::from_secs(3);
    let control = BleReadControl::new(Instant::now() + limit);
    control.queue()?;
    control.submit()?;
    let read = BleReadOperation::controlled(control.clone());
    let (ready, waiting) = mpsc::channel();
    let (done, result) = mpsc::channel();
    let worker = thread::spawn(move || {
        assert!(ready.send(()).is_ok());
        let _ = done.send(read.wait(limit));
    });
    assert!(waiting.recv_timeout(limit).is_ok());
    control.cancel();
    assert!(matches!(
        result.recv_timeout(Duration::from_millis(500)),
        Ok(Err(e)) if e.code() == ErrorCode::Cancelled
    ));
    assert!(worker.join().is_ok());
    control.complete(Ok(vec![42]));
    assert!(matches!(control.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Cancelled));
    Ok(())
}
