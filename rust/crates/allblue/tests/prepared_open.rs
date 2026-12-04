use allblue::{ALLBlue, Endpoint, Error, ErrorCode, OpenControl, OpenRetry, Result};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

#[test]
fn existing_custom_driver_attaches_once() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let endpoint = Endpoint::Custom(Box::new(move |_| {
        observed.fetch_add(1, Ordering::SeqCst);
        Err(Error::new(ErrorCode::Busy, "attach failed").with_transient_open())
    }));
    let control = OpenControl::new(Some(OpenRetry {
        max_attempts: 3,
        delay: Duration::ZERO,
        timeout: Duration::from_secs(2),
    }))?;
    assert!(
        matches!(ALLBlue::open_prepared_with_control(endpoint,&control), Err(e) if e.code() == ErrorCode::Busy)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[cfg(feature = "async")]
#[test]
fn dropping_prepared_future_cancels_control() -> Result<()> {
    let control = OpenControl::new(None)?;
    let endpoint = Endpoint::Custom(Box::new(|_| panic!("cancelled before polling")));
    drop(ALLBlue::open_prepared_with_control_async(
        endpoint,
        control.clone(),
    ));
    assert_eq!(
        control.remaining().unwrap_err().code(),
        ErrorCode::Cancelled
    );
    Ok(())
}
