use allblue_core::{BleObserver, Error, ErrorCode, Result};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[test]
fn emits_initial_change_and_error_in_order() -> Result<()> {
    let samples = Mutex::new(VecDeque::from([
        Ok(1),
        Ok(1),
        Ok(2),
        Err(Error::new(ErrorCode::Io, "read failed")),
    ]));
    let observer = BleObserver::new(Duration::from_millis(1), move || {
        samples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
            .unwrap_or_else(|| Err(Error::new(ErrorCode::Internal, "unexpected sample")))
    })?;
    assert_eq!(observer.next(Duration::ZERO)?, 1);
    assert_eq!(observer.next(Duration::from_secs(2))?, 2);
    assert!(matches!(observer.next(Duration::from_secs(2)), Err(e) if e.code() == ErrorCode::Io));
    assert!(matches!(observer.next(Duration::ZERO), Err(e) if e.code() == ErrorCode::Timeout));
    Ok(())
}

#[test]
fn cancel_wakes_the_reader_and_takes_priority_over_pending_events() -> Result<()> {
    let observer = Arc::new(BleObserver::new(Duration::from_secs(60), || Ok(true))?);
    assert!(observer.next(Duration::ZERO)?);
    let (ready, waiting) = mpsc::sync_channel(0);
    let reader = observer.clone();
    let thread = std::thread::spawn(move || {
        let _ = ready.send(());
        reader.next(Duration::from_secs(10))
    });
    assert!(waiting.recv_timeout(Duration::from_secs(2)).is_ok());
    observer.cancel();
    assert!(matches!(thread.join(), Ok(Err(e)) if e.code() == ErrorCode::Cancelled));
    assert!(matches!(observer.next(Duration::ZERO), Err(e) if e.code() == ErrorCode::Cancelled));

    let observer = BleObserver::new(Duration::from_secs(60), || Ok(false))?;
    observer.cancel();
    assert!(matches!(observer.next(Duration::ZERO), Err(e) if e.code() == ErrorCode::Cancelled));
    Ok(())
}
