use allblue_core::{
    ALLBlueDevice, ConnectionState, DeviceDetail, DeviceWatcher, DiscoveryBackend, DiscoverySink,
    Error, ErrorCode, Result, RingBuffer, SerialDetail, Transport, WatchHub,
};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Barrier};
use std::thread;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn independent_queues_partial_reads_overflow_and_terminal_doorbell() -> Result<()> {
    let hub = WatchHub::default();
    let ring = RingBuffer::default();
    let bells = Arc::new(AtomicUsize::new(0));
    let count = bells.clone();
    let mut bounded = hub.open_doorbell_watcher(
        2,
        Some(Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })),
    )?;
    let mut other = hub.watch();
    let mut state = hub.watch_state();
    for data in [b"01", b"23", b"45"] {
        hub.push_data(data);
        ring.push(data)?;
    }
    assert_eq!(other.next(), Some(b"01".to_vec()));
    assert_eq!(ring.try_read(&mut [0; 8])?, 6);
    let mut buf = [0; 3];
    assert_eq!(bounded.try_read(&mut buf)?, 3);
    assert_eq!(&buf, b"234");
    assert_eq!(bounded.next(), Some(b"5".to_vec()));
    assert_eq!(bounded.try_read(&mut buf)?, 0);
    // The independently scheduled doorbell may still be pending here.
    hub.push_data(b"tail");
    hub.push_state(ConnectionState::Connected);
    hub.push_state(ConnectionState::Disconnected);
    hub.close();
    assert_eq!(bells.load(Ordering::SeqCst), 3);
    assert_eq!(bounded.next(), Some(b"tail".to_vec()));
    assert!(matches!(bounded.try_read(&mut buf), Err(e) if e.code() == ErrorCode::Disconnected));
    assert_eq!(state.try_next()?, Some(ConnectionState::Connected));
    assert_eq!(state.next(), Some(ConnectionState::Disconnected));
    assert_eq!(state.next(), None);
    assert_eq!(hub.active_watchers(), 0);
    assert_eq!(hub.watch().next(), None);
    Ok(())
}

#[test]
fn doorbell_can_close_its_hub_and_failed_registration_is_silent() -> Result<()> {
    let hub = WatchHub::default();
    let target = hub.clone();
    let calls = Arc::new(AtomicUsize::default());
    let bells = calls.clone();
    let mut watcher = hub.open_doorbell_watcher(
        1,
        Some(Box::new(move || {
            bells.fetch_add(1, Ordering::SeqCst);
            target.close();
        })),
    )?;
    let producer = hub.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        producer.push_data(b"x");
        tx.send(())
    });
    assert_eq!(rx.recv_timeout(LIMIT), Ok(()));
    assert_eq!(watcher.next(), Some(b"x".to_vec()));
    assert_eq!(watcher.next(), None);
    hub.close(); // Drain the pending terminal doorbell.
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let failed = hub.open_doorbell_watcher(1, Some(Box::new(|| panic!("Unexpected doorbell"))));
    assert!(matches!(failed, Err(e) if e.code() == ErrorCode::Disconnected));
    Ok(())
}

#[test]
fn iterator_drop_unregisters_and_close_wakes_blocked_next() {
    let hub = WatchHub::default();
    let watcher = hub.watch();
    let states = hub.watch_state();
    assert_eq!(hub.active_watchers(), 2);
    drop((watcher, states));
    assert_eq!(hub.active_watchers(), 0);
    let mut waiting = hub.watch();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(waiting.next()));
    hub.close();
    assert_eq!(rx.recv_timeout(LIMIT), Ok(None));
}

#[test]
fn nested_callback_can_remove_outer_id_and_close_its_hub() -> Result<()> {
    let hub = WatchHub::default();
    let outer = Arc::new(AtomicU64::default());
    let id = outer.clone();
    let nested = hub.clone();
    let states = hub.watch_state();
    outer.store(
        hub.watch_with_callback(Box::new(move |bytes| {
            if bytes == b"outer" {
                nested.push_data(b"inner");
            } else {
                assert!(nested.unwatch(id.load(Ordering::SeqCst)).is_ok());
                nested.close();
            }
        }))?,
        Ordering::SeqCst,
    );
    let (tx, rx) = mpsc::channel();
    let sender = hub.clone();
    thread::spawn(move || {
        sender.push_data(b"outer");
        tx.send(())
    });
    assert_eq!(rx.recv_timeout(LIMIT), Ok(()));
    assert_eq!(
        states.into_iter().next(),
        Some(ConnectionState::Disconnected)
    );
    assert_eq!(hub.active_watchers(), 0);
    Ok(())
}

#[test]
fn external_unwatch_and_close_drain_even_after_self_removal() -> Result<()> {
    let hub = WatchHub::default();
    let id = Arc::new(AtomicU64::new(0));
    let id_in_cb = id.clone();
    let (entered_tx, entered_rx) = mpsc::channel();
    let release = Arc::new(Barrier::new(2));
    let wait = release.clone();
    let nested = hub.clone();
    id.store(
        hub.watch_with_callback(Box::new(move |_| {
            assert!(nested.unwatch(id_in_cb.load(Ordering::SeqCst)).is_ok());
            assert!(entered_tx.send(()).is_ok());
            wait.wait();
        }))?,
        Ordering::SeqCst,
    );
    let producer = hub.clone();
    thread::spawn(move || producer.push_data(b"x"));
    assert_eq!(entered_rx.recv_timeout(LIMIT), Ok(()));
    let (done_tx, done_rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    for close in [false, true] {
        let target = hub.clone();
        let id = id.load(Ordering::SeqCst);
        let done = done_tx.clone();
        let started = started_tx.clone();
        thread::spawn(move || {
            assert!(started.send(()).is_ok());
            if close {
                target.close();
            } else {
                assert!(target.unwatch(id).is_ok());
            }
            done.send(())
        });
    }
    for _ in 0..2 {
        assert_eq!(started_rx.recv_timeout(LIMIT), Ok(()));
    }
    assert_eq!(
        done_rx.recv_timeout(Duration::from_millis(50)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    release.wait();
    for _ in 0..2 {
        assert_eq!(done_rx.recv_timeout(LIMIT), Ok(()));
    }
    Ok(())
}

struct Scan(Arc<AtomicUsize>);
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn scan() -> Result<(DeviceWatcher, Arc<dyn DiscoverySink>, Arc<AtomicUsize>)> {
    let stops = Arc::new(AtomicUsize::default());
    let mut sink = None;
    let watcher = DeviceWatcher::open(2, None, |target| {
        sink = Some(target);
        Ok(Box::new(Scan(stops.clone())))
    })?;
    Ok((
        watcher,
        sink.ok_or_else(|| Error::new(ErrorCode::Internal, "Missing sink"))?,
        stops,
    ))
}

fn device() -> ALLBlueDevice {
    ALLBlueDevice {
        id: "port".into(),
        name: None,
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(SerialDetail {
            path: "port".into(),
            vid: None,
            pid: None,
            serial_number: None,
        }),
    }
}

#[test]
fn scan_drains_before_error_and_stops_once_on_drop() -> Result<()> {
    let (mut watcher, sink, stops) = scan()?;
    assert_eq!(watcher.try_next()?, None);
    sink.push_device(device());
    sink.report_error(Error::new(ErrorCode::Io, "Scan failed"));
    assert_eq!(watcher.next(), Some(device()));
    assert!(matches!(watcher.try_next(), Err(e) if e.code() == ErrorCode::Io));
    drop(watcher);
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    sink.push_device(device());
    let (watcher, _, stops) = scan()?;
    watcher.close();
    drop(watcher);
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    Ok(())
}

#[cfg(feature = "async")]
#[test]
fn all_streams_wake_for_data_and_termination() -> Result<()> {
    use futures_core::Stream;
    use std::{
        pin::Pin,
        task::{Context, Poll, Wake, Waker},
    };
    struct Bell(AtomicUsize);
    impl Wake for Bell {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let bell = Arc::new(Bell(AtomicUsize::default()));
    let waker = Waker::from(bell.clone());
    let mut cx = Context::from_waker(&waker);
    let hub = WatchHub::default();
    let mut bytes = hub.watch();
    let mut states = hub.watch_state();
    let (mut devices, sink, _) = scan()?;
    assert_eq!(Pin::new(&mut bytes).poll_next(&mut cx), Poll::Pending);
    assert_eq!(Pin::new(&mut states).poll_next(&mut cx), Poll::Pending);
    assert_eq!(Pin::new(&mut devices).poll_next(&mut cx), Poll::Pending);
    hub.push_data(b"hello");
    hub.push_state(ConnectionState::Connected);
    sink.push_device(device());
    assert_eq!(bell.0.load(Ordering::SeqCst), 3);
    assert_eq!(
        Pin::new(&mut bytes).poll_next(&mut cx),
        Poll::Ready(Some(b"hello".to_vec()))
    );
    assert_eq!(
        Pin::new(&mut states).poll_next(&mut cx),
        Poll::Ready(Some(ConnectionState::Connected))
    );
    assert_eq!(
        Pin::new(&mut devices).poll_next(&mut cx),
        Poll::Ready(Some(device()))
    );
    assert_eq!(Pin::new(&mut bytes).poll_next(&mut cx), Poll::Pending);
    assert_eq!(Pin::new(&mut states).poll_next(&mut cx), Poll::Pending);
    assert_eq!(Pin::new(&mut devices).poll_next(&mut cx), Poll::Pending);
    hub.close();
    devices.close();
    assert_eq!(bell.0.load(Ordering::SeqCst), 6);
    assert_eq!(Pin::new(&mut bytes).poll_next(&mut cx), Poll::Ready(None));
    assert_eq!(
        Pin::new(&mut states).poll_next(&mut cx),
        Poll::Ready(Some(ConnectionState::Disconnected))
    );
    assert_eq!(Pin::new(&mut states).poll_next(&mut cx), Poll::Ready(None));
    assert_eq!(Pin::new(&mut devices).poll_next(&mut cx), Poll::Ready(None));
    Ok(())
}
