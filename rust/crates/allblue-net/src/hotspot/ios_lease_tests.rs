use super::*;

fn persistent() -> WifiHotspotConfig {
    let mut cfg = request();
    cfg.join_once = false;
    cfg
}

#[test]
fn published_persistent_owner_wins_over_cancelled_installer_in_either_close_order() -> Result<()> {
    for close_first in [true, false] {
        let radio = ios_ownership::Radio::default();
        let cfg = persistent();
        let removed = Arc::new(AtomicUsize::new(0));
        let join = |joined| {
            let removed = removed.clone();
            let owner = radio.reserve(&cfg, move |_| {
                removed.fetch_add(1, Ordering::SeqCst);
            })?;
            ios_apply::Applied::new(false, joined, owner)
                .poll(&cfg, Instant::now(), |_, _| Ok(Some(info())))
        };
        let installer = join(true)?;
        let token = WifiJoinCancellation::default();
        let mut published = None;
        let result = installer.publish(Some(&token), |_| {
            let mut other = join(ios_apply::classify(true, 13)?)?.publish(None, |_| Ok(()))?;
            if close_first {
                other.close()?;
            }
            published = Some(other);
            token.cancel();
            Ok(())
        });
        assert_eq!(result.err().unwrap().code(), ErrorCode::Cancelled);
        published.unwrap().close()?;
        assert_eq!(removed.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[test]
fn provisional_persistent_reservation_does_not_veto_rollback() -> Result<()> {
    let cfg = persistent();
    let radio = ios_ownership::Radio::default();
    let (removed, events) = channel();
    let installer = radio.reserve(&cfg, |_| panic!("still reserved"))?;
    let pending = radio.reserve(&cfg, move |_| removed.send(()).unwrap())?;
    installer(ConfigAction::Remove);
    drop(installer);
    assert!(events.try_recv().is_err());
    drop(pending);
    assert!(events.try_recv().is_ok());
    Ok(())
}

#[test]
fn last_waiter_cancelled_during_lookup_or_first_observation_never_publishes() -> Result<()> {
    for joined in [true, ios_apply::classify(true, 13)?] {
        for during_lookup in [true, false] {
            let pool = Pool::default();
            let control = OpenControl::new(None)?;
            let (started, wait) = channel();
            let (removed, events) = channel();
            std::thread::scope(|scope| -> Result<()> {
                let waiter = scope.spawn(|| {
                    acquire_from(&pool, persistent(), true, &control, move |cfg, _| {
                        let cancel = cfg.cancellation.clone().unwrap();
                        let pause = move || {
                            started.send(()).unwrap();
                            let start = Instant::now();
                            while !cancel.is_cancelled() {
                                assert!(start.elapsed() < Duration::from_secs(3));
                                std::thread::sleep(Duration::from_millis(1));
                            }
                        };
                        let owner = ios_ownership::Radio::default().reserve(&cfg, move |_| {
                            removed.send(()).unwrap();
                        })?;
                        let mut session = ios_apply::Applied::new(false, joined, owner).poll(
                            &cfg,
                            Instant::now(),
                            |_, _| {
                                if during_lookup {
                                    pause();
                                }
                                Ok(Some(info()))
                            },
                        )?;
                        session.set_observer(Box::new(move |_| {
                            if !during_lookup {
                                pause();
                            }
                            Ok(Some(info()))
                        }));
                        Ok(session)
                    })
                });
                wait.recv_timeout(Duration::from_secs(2)).unwrap();
                control.cancel();
                assert_eq!(
                    waiter.join().unwrap().err().unwrap().code(),
                    ErrorCode::Cancelled
                );
                let result = events.recv_timeout(Duration::from_secs(2));
                assert!(!matches!(
                    result,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ));
                assert_eq!(result.is_ok(), joined);
                Ok(())
            })?;
        }
    }
    Ok(())
}
