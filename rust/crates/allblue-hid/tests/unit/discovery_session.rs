use super::*;

#[test]
fn shared_provider_failure_finishes_members_and_allows_restart() -> HidResult<()> {
    let source = Queue::new(4);
    let monitor = || {
        Ok(HidWatcher {
            queue: source.clone(),
            _subscription: None,
        })
    };
    let changes = ALLBlueHidDevice::watch_discovery_state()?;
    assert_eq!(changes.next_state(false), Some(false));
    let yes = subscribe_with(Some(|d: &ALLBlueHidInfo| d.id == "test"), monitor)?;
    let no = subscribe_with(Some(|_: &ALLBlueHidInfo| false), || {
        panic!("duplicate provider")
    })?;
    source.enqueue(ALLBlueHidInfo {
        id: "test".into(),
        ..Default::default()
    });
    assert_eq!(
        yes.queue
            .take(Some(Duration::from_secs(2)), |_| Ok(()))?
            .1
            .id,
        "test"
    );
    source.close(HidError::new(HidErrorCode::Io, "provider failed"));
    assert_eq!(changes.next_state(true), Some(true));
    assert_eq!(changes.next_state(true), Some(false));
    for subscriber in [&yes, &no] {
        assert!(
            matches!(subscriber.queue.take(Some(Duration::from_secs(2)), |_| Ok(())), Err(e) if e.code == HidErrorCode::Io)
        );
    }
    let fresh = Queue::new(4);
    let next = subscribe_with(None::<fn(&ALLBlueHidInfo) -> bool>, || {
        Ok(HidWatcher {
            queue: fresh,
            _subscription: None,
        })
    })?;
    source.enqueue(ALLBlueHidInfo::default());
    drop((yes, no));
    assert!(ALLBlueHidDevice::is_discovering()?);
    drop(next);
    assert!(!ALLBlueHidDevice::is_discovering()?);
    Ok(())
}
