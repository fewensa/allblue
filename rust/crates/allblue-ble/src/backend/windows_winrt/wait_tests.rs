use super::*;
use std::time::Duration;
use windows::Foundation::AsyncStatus;

const BUDGET: Duration = Duration::from_millis(250);
const OBSERVATION_LIMIT: Duration = Duration::from_millis(500);

#[test]
fn same_link_waits_observe_only_their_own_winrt_completion() -> Result<()> {
    let link = Arc::new(Link::default());
    let first = Arc::new(OnceLock::new());
    let late = link.completion_handler::<u32>(first.clone());
    let started = Instant::now();
    let control = WriteControl::new(started + BUDGET);
    let result = link.wait_completion(&first, Some(control.deadline()), Some(&control));
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Timeout));
    assert!(started.elapsed() < OBSERVATION_LIMIT);
    assert!(link.open());

    // B can attach its own completion immediately, while A remains pending.
    let second = Arc::new(OnceLock::new());
    let completion = link.completion_handler::<u32>(second.clone());
    let control = WriteControl::new(Instant::now() + BUDGET);
    completion
        .Invoke(None, AsyncStatus::Completed)
        .map_err(io)?;
    link.wait_completion(&second, Some(control.deadline()), Some(&control))?;
    assert!(first.get().is_none());

    // Keep A outstanding for over a second. Deliver its callback while a
    // different operation is pending, then deliver that operation's callback.
    std::thread::sleep(Duration::from_millis(1050).saturating_sub(started.elapsed()));
    let third = Arc::new(OnceLock::new());
    let completion = link.completion_handler::<u32>(third.clone());
    let control = WriteControl::new(Instant::now() + BUDGET);
    late.Invoke(None, AsyncStatus::Completed).map_err(io)?;
    assert!(first.get().is_some());
    assert!(third.get().is_none());
    completion
        .Invoke(None, AsyncStatus::Completed)
        .map_err(io)?;
    link.wait_completion(&third, Some(control.deadline()), Some(&control))?;
    assert!(link.open());
    Ok(())
}

#[test]
fn explicit_cancellation_preserves_link_and_disconnect_is_distinct() {
    let link = Arc::new(Link::default());
    let done = OnceLock::new();
    let control = WriteControl::new(Instant::now() + BUDGET);
    control.cancel();
    let result = link.wait_completion(&done, Some(control.deadline()), Some(&control));
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Cancelled));
    assert!(link.open());
    link.disconnect();
    let result = link.wait_completion(&done, Some(control.deadline()), Some(&control));
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
}
