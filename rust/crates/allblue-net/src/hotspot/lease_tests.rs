use super::*;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};

#[derive(Clone, Default)]
struct Radio {
    joins: Arc<AtomicUsize>,
    releases: Arc<AtomicUsize>,
    current: Arc<Mutex<Option<WifiHotspotInfo>>>,
}
fn info() -> WifiHotspotInfo {
    let local_ip = Ipv4Addr::LOCALHOST.into();
    WifiHotspotInfo {
        ssid: "Printer".into(),
        radio: WifiRadioInfo {
            bssid: Some("12:34:56:78:90:ab".into()),
            ..Default::default()
        },
        binding: crate::NetworkBinding {
            local_ip: Some(local_ip),
            ..Default::default()
        },
        local_ip,
        prefix_len: 8,
        gateway_ip: None,
    }
}
fn request() -> WifiHotspotConfig {
    WifiHotspotConfig::new(SsidMatch::Exact("Printer".into()))
}
impl Radio {
    fn join(self, _: WifiHotspotConfig, interactive: bool) -> Result<WifiHotspotSession> {
        if !interactive {
            return Err(Error::new(ErrorCode::Permission, "Join would prompt"));
        }
        self.joins.fetch_add(1, Ordering::SeqCst);
        let info = info();
        *self.current.lock().unwrap() = Some(info.clone());
        let mut session = WifiHotspotSession::new(info, move || {
            self.releases.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        session.set_observer(Box::new(move |_| Ok(self.current.lock().unwrap().clone())));
        Ok(session)
    }
    fn acquire(
        &self,
        pool: &Pool,
        config: WifiHotspotConfig,
        interactive: bool,
    ) -> Result<HotspotLease> {
        let radio = self.clone();
        acquire_from(
            pool,
            config,
            interactive,
            &OpenControl::new(None)?,
            move |cfg, interactive| radio.join(cfg, interactive),
        )
    }
}
#[test]
fn silent_reuse_releases_each_owner_and_rejects_conflicting_request() -> Result<()> {
    let pool = Pool::default();
    let radio = Radio::default();
    assert_eq!(
        radio.acquire(&pool, request(), false).err().unwrap().code(),
        ErrorCode::Permission
    );
    let tcp = radio.acquire(&pool, request(), true)?;
    let udp = radio.acquire(&pool, request(), false)?;
    assert_eq!(tcp.info().binding, udp.info().binding);
    assert_eq!(radio.joins.load(Ordering::SeqCst), 1);
    let mut other = request();
    other.ssid = SsidMatch::Exact("Other".into());
    assert_eq!(
        radio.acquire(&pool, other, true).err().unwrap().code(),
        ErrorCode::Busy
    );
    drop(udp);
    assert_eq!(radio.releases.load(Ordering::SeqCst), 0);
    drop(tcp);
    assert_eq!(radio.releases.load(Ordering::SeqCst), 1);
    Ok(())
}
#[test]
fn confirmed_loss_reaches_both_leases_and_a_replacement_is_independent() -> Result<()> {
    let pool = Pool::default();
    let radio = Radio::default();
    let first = radio.acquire(&pool, request(), true)?;
    let second = radio.acquire(&pool, request(), false)?;
    let (tx, rx) = channel();
    let listen = |lease: &HotspotLease, tx: Sender<()>| {
        lease.on_lost(move || {
            let _ = tx.send(());
        })
    };
    listen(&first, tx.clone())?;
    listen(&second, tx)?;
    radio.current.lock().unwrap().as_mut().unwrap().radio.bssid = Some("different".into());
    // A new borrower rechecks identity before it is allowed to create a socket.
    assert_eq!(
        radio.acquire(&pool, request(), false).err().unwrap().code(),
        ErrorCode::Disconnected
    );
    for _ in 0..2 {
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    let replacement = radio.acquire(&pool, request(), true)?;
    drop((first, second));
    assert_eq!(radio.releases.load(Ordering::SeqCst), 1);
    drop(replacement);
    assert_eq!(radio.releases.load(Ordering::SeqCst), 2);
    Ok(())
}
#[test]
fn one_cancelled_waiter_does_not_cancel_another_waiters_join() -> Result<()> {
    let pool = Arc::new(Pool::default());
    let control = OpenControl::new(None)?;
    let radio = Radio::default();
    let (started, wait) = channel();
    let (resume, next) = channel();
    std::thread::scope(|s| -> Result<()> {
        let first = s.spawn(|| {
            acquire_from(&pool, request(), true, &control, {
                let radio = radio.clone();
                move |cfg, interactive| {
                    started.send(()).unwrap();
                    next.recv_timeout(Duration::from_secs(3)).unwrap();
                    cfg.cancellation.as_ref().unwrap().check()?;
                    radio.join(cfg, interactive)
                }
            })
        });
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        let other = s.spawn(|| radio.acquire(&pool, request(), false));
        let group = pool.lock().unwrap().upgrade().unwrap();
        let state = group.lock();
        let (state, timeout) = group
            .changed
            .wait_timeout_while(state, Duration::from_secs(2), |s| s.users.len() != 2)
            .unwrap();
        assert!(!timeout.timed_out());
        drop(state);
        control.cancel();
        assert_eq!(
            first.join().unwrap().err().unwrap().code(),
            ErrorCode::Cancelled
        );
        resume.send(()).unwrap();
        let lease = other.join().unwrap()?;
        assert_eq!(radio.joins.load(Ordering::SeqCst), 1);
        drop(lease);
        assert_eq!(radio.releases.load(Ordering::SeqCst), 1);
        Ok(())
    })
}

#[test]
fn cancelled_last_waiter_releases_a_late_session_before_replacement() -> Result<()> {
    let pool = Pool::default();
    let control = OpenControl::new(None)?;
    let radio = Radio::default();
    let (started, wait) = channel();
    let (resume, next) = channel();
    std::thread::scope(|s| -> Result<()> {
        let cancelled = s.spawn(|| {
            acquire_from(&pool, request(), true, &control, {
                let radio = radio.clone();
                move |cfg, interactive| {
                    started.send(()).unwrap();
                    next.recv_timeout(Duration::from_secs(2)).unwrap();
                    assert!(cfg.cancellation.as_ref().unwrap().is_cancelled());
                    radio.join(cfg, interactive)
                }
            })
        });
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        control.cancel();
        assert_eq!(
            cancelled.join().unwrap().err().unwrap().code(),
            ErrorCode::Cancelled
        );
        resume.send(()).unwrap();
        let lease = radio.acquire(&pool, request(), true)?;
        assert_eq!(radio.releases.load(Ordering::SeqCst), 1);
        drop(lease);
        assert_eq!(radio.releases.load(Ordering::SeqCst), 2);
        Ok(())
    })
}

fn already_associated(cfg: WifiHotspotConfig, removed: Sender<()>) -> Result<WifiHotspotSession> {
    let applied = ios_apply::Applied::new(
        cfg.join_once,
        ios_apply::classify(true, 13)?,
        move |action| {
            if matches!(action, ConfigAction::Remove) {
                removed.send(()).unwrap();
            }
        },
    );
    let mut session = applied.poll(&cfg, Instant::now(), |_, _| Ok(Some(info())))?;
    session.set_observer(Box::new(|_| Ok(Some(info()))));
    Ok(session)
}

#[test]
fn already_associated_close_removes_only_temporary_configuration_once() -> Result<()> {
    for temporary in [true, false] {
        let mut cfg = request();
        cfg.join_once = temporary;
        let (removed, events) = channel();
        let mut session = already_associated(cfg, removed)?;
        assert!(events.try_recv().is_err());
        session.close()?;
        assert_eq!(events.try_recv().is_ok(), temporary);
        session.close()?;
        drop(session);
        assert!(events.try_recv().is_err());
    }
    Ok(())
}

#[test]
fn already_associated_cleanup_waits_for_last_lease() -> Result<()> {
    for temporary in [true, false] {
        let pool = Pool::default();
        let mut cfg = request();
        cfg.join_once = temporary;
        cfg.ssid = SsidMatch::Prefix("Print".into());
        let (removed, events) = channel();
        let control = OpenControl::new(None)?;
        let first = acquire_from(&pool, cfg.clone(), true, &control, move |cfg, _| {
            already_associated(cfg, removed)
        })?;
        let second = acquire_from(&pool, cfg, false, &control, |_, _| {
            panic!("unexpected join")
        })?;
        drop(first);
        assert!(events.try_recv().is_err());
        drop(second);
        assert_eq!(events.try_recv().is_ok(), temporary);
        assert!(events.try_recv().is_err());
    }
    Ok(())
}

#[test]
fn ios_preassociated_lease_releases_original_match_only_for_last_temporary_owner() -> Result<()> {
    for ssid in [
        SsidMatch::Exact("Printer".into()),
        SsidMatch::Prefix("Print".into()),
    ] {
        for temporary in [true, false] {
            let pool = Pool::default();
            let mut cfg = WifiHotspotConfig::new(ssid.clone());
            cfg.join_once = temporary;
            let (removed, events) = channel();
            let control = OpenControl::new(None)?;
            let first = acquire_from(
                &pool,
                cfg.clone(),
                false,
                &control,
                move |cfg, interactive| {
                    assert!(!interactive);
                    let mut session = borrow_matching(
                        &cfg,
                        |pattern| Ok(Some(info()).filter(|network| pattern.matches(&network.ssid))),
                        Some(
                            ios_ownership::Radio::default().reserve(&cfg, move |target| {
                                removed.send(target.clone()).unwrap()
                            })?,
                        ),
                    )?
                    .expect("the current network matches the request");
                    session.set_observer(Box::new(|_| Ok(Some(info()))));
                    Ok(session)
                },
            )?;
            let second =
                acquire_from(&pool, cfg, true, &control, |_, _| panic!("unexpected join"))?;
            drop(first);
            assert!(events.try_recv().is_err());
            drop(second);
            assert_eq!(events.try_recv().ok(), temporary.then(|| ssid.clone()));
            assert!(events.try_recv().is_err());
        }
    }
    Ok(())
}

#[test]
fn non_ios_matches_are_borrowed_without_changing_the_network() -> Result<()> {
    for ssid in [
        SsidMatch::Exact("Printer".into()),
        SsidMatch::Prefix("Print".into()),
    ] {
        for temporary in [true, false] {
            let radio = Radio::default();
            *radio.current.lock().unwrap() = Some(info());
            let mut cfg = WifiHotspotConfig::new(ssid.clone());
            cfg.join_once = temporary;
            let mut session = borrow_matching(
                &cfg,
                |pattern| {
                    Ok(radio
                        .current
                        .lock()
                        .unwrap()
                        .clone()
                        .filter(|network| pattern.matches(&network.ssid)))
                },
                None::<fn(ConfigAction)>,
            )?
            .unwrap();
            session.close()?;
            drop(session);
            assert_eq!(
                radio.current.lock().unwrap().as_ref().unwrap().ssid,
                "Printer"
            );
        }
    }
    Ok(())
}

#[test]
fn unmatched_or_failed_lookup_never_removes_an_ios_configuration() -> Result<()> {
    let remove = Some(|_| panic!("no configuration was borrowed"));
    assert!(borrow_matching(&request(), |_| Ok(None), remove)?.is_none());
    let result = borrow_matching(&request(), |_| Err(Error::timeout()), remove);
    assert_eq!(result.err().unwrap().code(), ErrorCode::Timeout);
    Ok(())
}

#[test]
fn macos_failed_confirmation_rolls_back_only_new_associations() {
    for temporary in [true, false] {
        for borrowed in [true, false] {
            for reason in [ErrorCode::Timeout, ErrorCode::Cancelled] {
                let mut cfg = request();
                cfg.join_once = temporary;
                cfg.timeout = Duration::ZERO;
                if reason == ErrorCode::Cancelled {
                    let token = WifiJoinCancellation::default();
                    token.cancel();
                    cfg.cancellation = Some(token);
                }
                let mut released = false;
                let result = macos_association::confirm(
                    &cfg,
                    "Printer",
                    borrowed,
                    || panic!("already stopped"),
                    || released = true,
                );
                assert_eq!(result.unwrap_err().code(), reason);
                assert_eq!(released, !borrowed);
            }
        }
    }
}

#[test]
fn macos_prefix_confirms_only_the_selected_network() -> Result<()> {
    let cfg = WifiHotspotConfig::new(SsidMatch::Prefix("Print".into()));
    let mut other = info();
    other.ssid = "Printer-Other".into();
    let mut observations = [other, info()].into_iter();
    let details = macos_association::confirm(
        &cfg,
        "Printer",
        false,
        || Ok(observations.next()),
        || panic!("unexpected rollback"),
    )?;
    assert_eq!(details.ssid, "Printer");
    Ok(())
}

#[test]
fn explicit_and_borrowed_ios_owners_release_only_after_both_close() -> Result<()> {
    for explicit_first in [true, false] {
        for close_explicit_first in [true, false] {
            for temporary in [true, false] {
                let radio = ios_ownership::Radio::default();
                let pool = Pool::default();
                let mut cfg = WifiHotspotConfig::new(SsidMatch::Prefix("Print".into()));
                cfg.join_once = temporary;
                let (removed, events) = channel();
                let explicit = || -> Result<WifiHotspotSession> {
                    let tx = removed.clone();
                    let remove =
                        radio.reserve(&cfg, move |target| tx.send(target.clone()).unwrap())?;
                    let joined = if explicit_first {
                        true
                    } else {
                        ios_apply::classify(true, 13)?
                    };
                    ios_apply::Applied::new(temporary, joined, remove)
                        .poll(&cfg, Instant::now(), |_, _| Ok(Some(info())))?
                        .publish(None, |_| Ok(()))
                };
                let endpoint = || {
                    let radio = radio.clone();
                    let tx = removed.clone();
                    acquire_from(
                        &pool,
                        cfg.clone(),
                        false,
                        &OpenControl::new(None)?,
                        move |cfg, _| {
                            let remove = radio
                                .reserve(&cfg, move |target| tx.send(target.clone()).unwrap())?;
                            let mut session =
                                borrow_matching(&cfg, |_| Ok(Some(info())), Some(remove))?.unwrap();
                            session.set_observer(Box::new(|_| Ok(Some(info()))));
                            Ok(session)
                        },
                    )
                };
                let (mut session, lease) = if explicit_first {
                    (explicit()?, endpoint()?)
                } else {
                    let lease = endpoint()?;
                    (explicit()?, lease)
                };
                if close_explicit_first {
                    session.close()?;
                    assert!(events.try_recv().is_err());
                    drop(lease);
                } else {
                    drop(lease);
                    assert!(events.try_recv().is_err());
                    session.close()?;
                }
                assert_eq!(events.try_recv().ok(), temporary.then(|| cfg.ssid.clone()));
                assert!(events.try_recv().is_err());
            }
        }
    }
    Ok(())
}

#[test]
fn temporary_ios_lease_cannot_remove_a_live_persistent_configuration() -> Result<()> {
    let radio = ios_ownership::Radio::default();
    let mut cfg = request();
    cfg.join_once = false;
    let owner = radio.reserve(&cfg, |_| panic!("persistent configuration removed"))?;
    let mut session = ios_apply::Applied::new(false, true, owner)
        .poll(&cfg, Instant::now(), |_, _| Ok(Some(info())))?
        .publish(None, |_| Ok(()))?;
    cfg.join_once = true;
    assert_eq!(
        radio.reserve(&cfg, |_| ()).err().unwrap().code(),
        ErrorCode::Busy
    );
    session.close()?;
    drop(radio.reserve(&cfg, |_| ())?);
    Ok(())
}

#[test]
fn ios_cancellation_during_publication_rolls_back_only_new_persistent_joins() -> Result<()> {
    for joined in [true, ios_apply::classify(true, 13)?] {
        for cancel_during_callback in [true, false] {
            let mut cfg = request();
            cfg.join_once = false;
            let token = WifiJoinCancellation::default();
            let (removed, events) = channel();
            let session = ios_apply::Applied::new(false, joined, move |action| {
                if matches!(action, ConfigAction::Remove) {
                    removed.send(()).unwrap();
                }
            })
            .poll(&cfg, Instant::now(), |_, _| Ok(Some(info())))?;
            let result = session.publish(Some(&token), |_| {
                if cancel_during_callback {
                    token.cancel();
                }
                Ok(())
            });
            if cancel_during_callback {
                assert_eq!(result.err().unwrap().code(), ErrorCode::Cancelled);
            } else {
                let mut session = result?;
                token.cancel();
                session.close()?;
            }
            assert_eq!(events.try_recv().is_ok(), cancel_during_callback && joined);
        }
    }
    Ok(())
}

#[path = "ios_lease_tests.rs"]
mod ios_lease_tests;
