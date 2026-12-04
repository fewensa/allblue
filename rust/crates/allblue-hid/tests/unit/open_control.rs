use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Arc,
};

fn control(delay: Duration, timeout: Duration) -> HidResult<HidOpenControl> {
    HidOpenControl::new(Some(OpenRetry {
        max_attempts: 3,
        delay,
        timeout,
    }))
}

#[test]
fn acquisition_classification_controls_attempts() -> HidResult<()> {
    for (classified, expected) in [(true, 2), (false, 1)] {
        let count = Arc::new(AtomicUsize::new(0));
        let attempts = count.clone();
        let result = control(Duration::ZERO, Duration::from_secs(2))?.acquire(move |retry| {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                *retry = classified;
                return Err(HidError::new(HidErrorCode::Busy, "busy"));
            }
            Ok(())
        });
        assert_eq!(result.is_ok(), classified);
        assert_eq!(count.load(Ordering::SeqCst), expected);
    }
    let result: HidResult<()> = control(Duration::from_secs(60), Duration::from_millis(50))?
        .acquire(|retry| {
            *retry = true;
            Err(HidError::new(HidErrorCode::Busy, "handle in use"))
        });
    assert!(matches!(result, Err(e) if e.code == HidErrorCode::Timeout));
    Ok(())
}

#[test]
fn cancellation_releases_late_acquisition() -> Result<(), Box<dyn std::error::Error>> {
    struct Acquired(mpsc::Sender<()>);
    impl Drop for Acquired {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let control = HidOpenControl::new(None)?;
    let (start_tx, start_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (drop_tx, drop_rx) = mpsc::channel();
    let caller = control.clone();
    let thread = std::thread::spawn(move || {
        caller.acquire(move |_| {
            start_tx.send(()).map_err(|_| HidError::disconnected())?;
            release_rx.recv().map_err(|_| HidError::disconnected())?;
            Ok(Acquired(drop_tx.clone()))
        })
    });
    start_rx.recv_timeout(Duration::from_secs(2))?;
    control.cancel();
    assert!(matches!(thread.join(), Ok(Err(e)) if e.code == HidErrorCode::Cancelled));
    release_tx.send(())?;
    drop_rx.recv_timeout(Duration::from_secs(2))?;
    Ok(())
}
