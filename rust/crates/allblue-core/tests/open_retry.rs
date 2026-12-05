#![allow(clippy::unwrap_used)] // Test fixtures fail immediately on unexpected thread, socket or channel errors.
use allblue_core::{Error, ErrorCode, OpenControl, OpenRetry, Result};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

fn retry(attempts: u32, delay: u64, timeout: u64) -> OpenRetry {
    OpenRetry {
        max_attempts: attempts,
        delay: Duration::from_millis(delay),
        timeout: Duration::from_millis(timeout),
    }
}
fn transient() -> Error {
    Error::new(ErrorCode::Busy, "temporary").with_transient_open()
}

#[test]
fn validate_and_classify_attempts() -> Result<()> {
    for invalid in [retry(0, 0, 10), retry(1, 0, 0)] {
        assert!(
            matches!(OpenControl::new(Some(invalid)), Err(e) if e.code() == ErrorCode::InvalidArg)
        );
    }
    let attempts = Arc::new(AtomicU32::new(0));
    let calls = attempts.clone();
    OpenControl::new(Some(retry(2, 0, 2000)))?.run(true, move |_| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(transient())
        } else {
            Ok(())
        }
    })?;
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    for (policy, repeatable, error) in [
        (None, true, transient()),
        (Some(retry(3, 0, 2000)), false, transient()),
        (
            Some(retry(3, 0, 2000)),
            true,
            Error::new(ErrorCode::Io, "unclassified"),
        ),
        (
            Some(retry(3, 0, 2000)),
            true,
            Error::disconnected().with_transient_open(),
        ),
        (
            Some(retry(3, 0, 2000)),
            true,
            Error::new(ErrorCode::Permission, "denied").with_transient_open(),
        ),
    ] {
        attempts.store(0, Ordering::SeqCst);
        let calls = attempts.clone();
        let code = error.code();
        let e = OpenControl::new(policy)?
            .run::<()>(repeatable, move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                Err(error.clone())
            })
            .unwrap_err();
        assert_eq!(code, e.code());
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
    }
    Ok(())
}
#[test]
fn preparation_and_delay_consume_same_deadline() -> Result<()> {
    let control = OpenControl::new(Some(retry(3, 10_000, 30)))?;
    assert_eq!(
        control
            .run::<()>(true, |_| Err(transient()))
            .unwrap_err()
            .code(),
        ErrorCode::Timeout
    );
    assert_eq!(
        control
            .run::<()>(true, |_| panic!("already expired"))
            .unwrap_err()
            .code(),
        ErrorCode::Timeout
    );
    Ok(())
}
#[test]
fn cancel_during_delay() -> Result<()> {
    let control = OpenControl::new(Some(retry(3, 10_000, 20_000)))?;
    let task = control.clone();
    let (started, wait) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        task.run::<()>(true, move |_| {
            started.send(()).unwrap();
            Err(transient())
        })
    });
    wait.recv_timeout(Duration::from_secs(2)).unwrap();
    control.cancel();
    assert_eq!(
        thread.join().unwrap().unwrap_err().code(),
        ErrorCode::Cancelled
    );
    Ok(())
}

#[test]
fn cancel_inflight_and_dispose_late_success() -> Result<()> {
    struct Owned(mpsc::Sender<()>);
    impl Drop for Owned {
        fn drop(&mut self) {
            self.0.send(()).unwrap();
        }
    }
    let control = OpenControl::new(None)?;
    let task = control.clone();
    let (started, wait) = mpsc::channel();
    let (finish, release) = mpsc::channel();
    let (closed, observed) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        task.run(true, move |_| {
            started.send(()).unwrap();
            release.recv().unwrap();
            Ok(Owned(closed.clone()))
        })
    });
    wait.recv_timeout(Duration::from_secs(2)).unwrap();
    control.cancel();
    assert!(matches!(thread.join().unwrap(),Err(e) if e.code()==ErrorCode::Cancelled));
    finish.send(()).unwrap();
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    Ok(())
}
