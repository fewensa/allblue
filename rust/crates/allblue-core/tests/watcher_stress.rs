#![allow(clippy::unwrap_used)]
use allblue_core::{ConnectionState, Result, WatchHub, WatcherOptions};
use std::sync::{mpsc, Arc, Barrier};
use std::thread;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(5);

#[test]
fn reliable_waiters_release_on_unwatch_and_close() -> Result<()> {
    for close_hub in [false, true] {
        let hub = WatchHub::default();
        let slow = hub.watch_bytes_with_options(WatcherOptions::reliable(1));
        let other = hub.watch_packets_with_options(WatcherOptions::reliable(1));
        let (seen, arrived) = mpsc::channel();
        let observer = hub.clone();
        let id = hub.watch_with_callback(Box::new(move |b| {
            if b == [2] {
                let _ = seen.send(());
            }
        }))?;
        let state = hub.watch_state();
        hub.push_data(&[1]);
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            observer.push_data(&[2]);
            let _ = done.send(());
        });
        arrived.recv_timeout(LIMIT).unwrap();
        assert!(finished.try_recv().is_err());
        if close_hub {
            hub.close();
        } else {
            slow.close();
            other.close();
            hub.unwatch(id)?;
            hub.close();
        }
        assert_eq!(state.try_next()?, Some(ConnectionState::Disconnected));
        finished.recv_timeout(LIMIT).unwrap();
        assert_eq!(hub.active_watchers(), 0);
    }
    Ok(())
}

#[test]
fn subscriptions_race_with_publish_and_terminal_delivery() {
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        for _ in 0..32 {
            let hub = WatchHub::default();
            let start = Barrier::new(4);
            thread::scope(|scope| {
                for _ in 0..2 {
                    scope.spawn(|| {
                        start.wait();
                        for _ in 0..32 {
                            let packets = hub.watch_packets();
                            hub.push_data(b"x");
                            packets.close();
                        }
                    });
                }
                let terminal = hub.watch_state();
                let callback = hub.clone();
                let id = Arc::new(std::sync::OnceLock::new());
                let own = id.clone();
                id.set(
                    hub.watch_with_callback(Box::new(move |_| {
                        let _ = callback.unwatch(*own.get().unwrap());
                        callback.close();
                    }))
                    .unwrap(),
                )
                .unwrap();
                scope.spawn(|| {
                    start.wait();
                    hub.push_data(b"close");
                });
                start.wait();
                assert_eq!(
                    terminal.into_iter().next(),
                    Some(ConnectionState::Disconnected)
                );
            });
            assert_eq!(hub.active_watchers(), 0);
        }
        done.send(()).unwrap();
    });
    finished.recv_timeout(LIMIT).unwrap();
}

#[test]
fn stalled_callback_leaves_publisher_and_state_queue_available() -> Result<()> {
    let hub = WatchHub::default();
    let (entered, waiting) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    hub.watch_with_callback(Box::new(move |bytes| {
        if bytes != b"first" {
            return;
        }
        entered.send(()).unwrap();
        wait.lock().unwrap().recv_timeout(LIMIT).unwrap();
    }))?;
    let fast = hub.watch_packets_with_options(WatcherOptions::broadcast(2));
    let state = hub.watch_state();
    hub.push_data(b"first");
    waiting.recv_timeout(LIMIT).unwrap();
    hub.push_data(b"second");
    assert_eq!(fast.try_next()?.unwrap().data, b"first");
    assert_eq!(fast.try_next()?.unwrap().data, b"second");
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        hub.close();
        done.send(()).unwrap();
    });
    assert_eq!(
        state.into_iter().next(),
        Some(ConnectionState::Disconnected)
    );
    release.send(()).unwrap();
    finished.recv_timeout(LIMIT).unwrap();
    Ok(())
}
