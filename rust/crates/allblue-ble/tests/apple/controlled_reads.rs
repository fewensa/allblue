use super::{
    read::{Action, Reads},
    BleReadControl, BleReadMatcher, BleReadOperation,
};
use allblue_core::{Error, ErrorCode, Result};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(3);

fn queued(deadline: Instant) -> Result<(BleReadControl, BleReadOperation)> {
    let control = BleReadControl::new(deadline);
    control.queue()?;
    Ok((control.clone(), BleReadOperation::controlled(control)))
}

fn matcher() -> Result<BleReadMatcher> {
    BleReadMatcher::new(1, vec![42], Some(3))
}

fn complete(action: Action) {
    match action {
        Action::Complete(reply, value) => reply.complete(value),
        action => panic!("expected read completion, got {action:?}"),
    }
}

#[test]
fn controlled_read_has_independent_wait_slices_and_protocol_matcher() -> Result<()> {
    let mut reads = Reads::default();
    let (control, read) = queued(Instant::now() + LIMIT)?;
    assert!(control.deadline() > Instant::now());
    let rule = matcher()?;
    assert!(matches!(
        reads.begin_controlled(1, true, Some(rule.clone()), control),
        Ok(Action::Read)
    ));
    assert_eq!(read.wait(Duration::ZERO)?, None);
    assert!(matches!(
        reads.value(1, Ok(vec![0, 42, 1, 2])),
        Action::Notification(Ok(_))
    ));
    assert!(matches!(
        reads.value(1, Ok(vec![42, 0, 1])),
        Action::Notification(Ok(_))
    ));
    assert_eq!(read.wait(Duration::ZERO)?, None);
    let response = vec![0, 42, 1];
    assert!(rule.matches(&response));
    complete(reads.value(1, Ok(response.clone())));
    assert_eq!(read.wait(Duration::ZERO)?, Some(response.clone()));
    assert_eq!(read.wait(Duration::ZERO)?, Some(response));
    Ok(())
}

#[test]
fn expired_or_cancelled_queued_read_does_not_consume_a_callback_slot() -> Result<()> {
    assert!(matches!(
        BleReadControl::new(Instant::now()).queue(),
        Err(e) if e.code() == ErrorCode::Timeout
    ));
    let mut reads = Reads::default();
    let (control, read) = queued(Instant::now() + LIMIT)?;
    control.cancel();
    assert!(
        matches!(reads.begin_controlled(1, true, Some(matcher()?), control),
        Err(e) if e.code() == ErrorCode::Cancelled)
    );
    assert!(matches!(read.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Cancelled));
    let (next, _next_read) = queued(Instant::now() + LIMIT)?;
    assert!(matches!(
        reads.begin_controlled(1, true, Some(matcher()?), next),
        Ok(Action::Read)
    ));
    Ok(())
}

#[test]
fn operation_timeout_and_drop_keep_late_read_out_of_next_operation() -> Result<()> {
    let mut reads = Reads::default();
    let (control, read) = queued(Instant::now() + Duration::from_millis(250))?;
    assert!(matches!(
        reads.begin_controlled(1, true, Some(matcher()?), control),
        Ok(Action::Read)
    ));
    assert!(matches!(read.wait(LIMIT), Err(e) if e.code() == ErrorCode::Timeout));

    let (next, next_read) = queued(Instant::now() + LIMIT)?;
    assert!(
        matches!(reads.begin_controlled(1, true, Some(matcher()?), next.clone()),
        Err(e) if e.code() == ErrorCode::Busy)
    );
    // An ambiguous error does not drain the original subscribed read.
    assert!(matches!(
        reads.value(1, Err(Error::new(ErrorCode::Io, "value error"))),
        Action::Notification(Err(_))
    ));
    assert!(
        matches!(reads.begin_controlled(1, true, Some(matcher()?), next.clone()),
        Err(e) if e.code() == ErrorCode::Busy)
    );
    complete(reads.value(1, Ok(vec![0, 42, 1])));
    assert!(matches!(read.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Timeout));
    assert!(matches!(
        reads.begin_controlled(1, true, Some(matcher()?), next.clone()),
        Ok(Action::Read)
    ));
    assert_eq!(next_read.wait(Duration::ZERO)?, None);

    drop(next_read);
    assert!(matches!(next.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Cancelled));
    let (last, last_read) = queued(Instant::now() + LIMIT)?;
    assert!(
        matches!(reads.begin_controlled(1, true, Some(matcher()?), last.clone()),
        Err(e) if e.code() == ErrorCode::Busy)
    );
    complete(reads.value(1, Ok(vec![0, 42, 2])));
    assert!(matches!(
        reads.begin_controlled(1, true, Some(matcher()?), last),
        Ok(Action::Read)
    ));
    complete(reads.value(1, Ok(vec![0, 42, 3])));
    assert_eq!(last_read.wait(Duration::ZERO)?, Some(vec![0, 42, 3]));
    Ok(())
}

#[test]
fn controlled_read_reports_native_error_and_disconnect_without_toggling() -> Result<()> {
    let mut reads = Reads::default();
    let (unmatched, no_read) = queued(Instant::now() + LIMIT)?;
    let start = reads.begin_controlled(1, true, None, unmatched.clone());
    assert!(matches!(start, Err(ref e) if e.code() == ErrorCode::Unsupported));
    unmatched.complete(start.map(|_| vec![]));
    assert!(matches!(no_read.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Unsupported));

    let (plain, plain_read) = queued(Instant::now() + LIMIT)?;
    assert!(matches!(
        reads.begin_controlled(1, false, None, plain),
        Ok(Action::Read)
    ));
    complete(reads.value(1, Err(Error::new(ErrorCode::Io, "unsubscribed read error"))));
    assert!(matches!(plain_read.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Io));

    let (last, last_read) = queued(Instant::now() + LIMIT)?;
    assert!(matches!(
        reads.begin_controlled(1, true, Some(matcher()?), last),
        Ok(Action::Read)
    ));
    reads.close(&Error::disconnected());
    assert!(
        matches!(last_read.wait(Duration::ZERO), Err(e) if e.code() == ErrorCode::Disconnected)
    );
    Ok(())
}
