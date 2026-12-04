use super::*;
use std::{sync::atomic::AtomicU64, time::Duration};

const SAVED_ID: &str = "Bluetooth#BluetoothA0:B1:c2:D3:E4:F5-01:23:aB:CD:ef:12";
const FAST_ID: &str = "Bluetooth#BluetoothA0:B1:c2:D3:E4:F5-01:23:AB:CD:EF:13";
const WINDOW: Duration = Duration::from_millis(750);
const TEST_WAIT: Duration = Duration::from_secs(3);

struct Fixture {
    _scan: WindowsClassicScan,
    ingress: Ingress,
    epoch: Instant,
    clock_ms: Arc<AtomicU64>,
    records: Receiver<(Instant, Result<WindowsClassicEvent>)>,
    provider_stopped: Receiver<()>,
}

struct StopNotice(mpsc::Sender<()>);

impl Drop for StopNotice {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

impl Fixture {
    fn new(include_initial: bool, paired_only: bool) -> Self {
        let epoch = Instant::now();
        let mut options = WindowsClassicDiscoveryOptions::new(epoch + WINDOW);
        options.include_initial = include_initial;
        options.paired_only = paired_only;
        let (ready, configured) = mpsc::channel();
        let (stopped, provider_stopped) = mpsc::channel();
        let (events, records) = mpsc::channel();
        let clock_ms = Arc::new(AtomicU64::new(0));
        let clock = clock_ms.clone();
        let delivery_clock = clock_ms.clone();
        let scan = WindowsClassicScan::spawn(
            options,
            move |event| {
                let delivered =
                    epoch + Duration::from_millis(delivery_clock.load(Ordering::Acquire));
                let _ = events.send((delivered, event));
            },
            move |ingress| {
                assert!(ready.send(ingress).is_ok());
                Ok(StopNotice(stopped))
            },
            move || epoch + Duration::from_millis(clock.load(Ordering::Acquire)),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let ingress = configured
            .recv_timeout(TEST_WAIT)
            .unwrap_or_else(|error| panic!("{error}"));
        Self {
            _scan: scan,
            ingress,
            epoch,
            clock_ms,
            records,
            provider_stopped,
        }
    }

    fn set_time(&self, ms: u64) -> Instant {
        self.clock_ms.store(ms, Ordering::Release);
        self.epoch + Duration::from_millis(ms)
    }

    fn observe(&self, id: &str, name: Option<&str>, paired: Option<bool>) {
        let at = self.epoch + Duration::from_millis(self.clock_ms.load(Ordering::Acquire));
        self.ingress.send(Input::Device {
            stamp: self.ingress.stamp(at),
            id: id.into(),
            change: Change::Upsert {
                name: name.map(str::to_owned),
                paired,
            },
        });
    }

    fn next(&self) -> WindowsClassicEvent {
        let (_, event) = self
            .records
            .recv_timeout(TEST_WAIT)
            .unwrap_or_else(|error| panic!("{error}"));
        event.unwrap_or_else(|error| panic!("{error}"))
    }

    fn finished(&self) {
        assert!(self.provider_stopped.recv_timeout(TEST_WAIT).is_ok());
        assert!(matches!(
            self.records.recv_timeout(TEST_WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}

#[test]
fn paired_inventory_and_watcher_changes_keep_the_exact_saved_id() -> Result<()> {
    for name in ["Older name", "Newer name"] {
        let scan = Fixture::new(true, true);
        scan.observe(FAST_ID, Some("Unpaired"), Some(false));
        scan.observe(SAVED_ID, Some(name), Some(true));
        let WindowsClassicEvent::Added(initial) = scan.next() else {
            panic!("expected paired inventory");
        };
        assert_eq!(
            initial.provenance,
            WindowsClassicProvenance::InitialEnumeration
        );
        assert_eq!(initial.device.id, SAVED_ID);
        assert_eq!(initial.device.name.as_deref(), Some(name));
        assert!(initial.device.detail.paired);
        assert_eq!(
            crate::config::parse_address(&initial.device.id)?,
            crate::config::parse_address(concat!("01:", "23:", "AB:", "CD:", "EF:", "12"))?
        );

        let boundary = scan.set_time(50);
        scan.ingress.enumeration_completed(boundary);
        assert!(matches!(
            scan.next(),
            WindowsClassicEvent::InitialEnumerationCompleted { received_at } if received_at == boundary
        ));
        scan.observe(SAVED_ID, Some("Renamed"), None);
        let WindowsClassicEvent::Updated(update) = scan.next() else {
            panic!("expected a metadata update to the existing peer");
        };
        assert_eq!(update.provenance, WindowsClassicProvenance::WatcherChange);
        assert_eq!(update.device.id, SAVED_ID);
        assert_eq!(update.device.name.as_deref(), Some("Renamed"));
        assert!(update.device.detail.paired);

        scan.observe(SAVED_ID, None, Some(false));
        let WindowsClassicEvent::Removed(removed) = scan.next() else {
            panic!("expected the peer to leave the paired view");
        };
        assert_eq!(removed.device.id, SAVED_ID);
        scan.observe(SAVED_ID, None, Some(true));
        let WindowsClassicEvent::Added(paired_again) = scan.next() else {
            panic!("expected the peer to reenter the paired view");
        };
        assert_eq!(paired_again.device.id, SAVED_ID);
    }
    Ok(())
}

#[test]
fn skipping_initial_inventory_does_not_promote_delayed_initial_records() {
    let scan = Fixture::new(false, false);
    let initial_callback_entry = scan.set_time(10);
    scan.observe(SAVED_ID, Some("Cached"), Some(true));
    scan.ingress.enumeration_completed(scan.set_time(80));
    assert!(matches!(
        scan.next(),
        WindowsClassicEvent::InitialEnumerationCompleted { .. }
    ));

    scan.ingress.send(Input::Device {
        stamp: scan.ingress.stamp(initial_callback_entry),
        id: FAST_ID.into(),
        change: Change::Upsert {
            name: None,
            paired: Some(false),
        },
    });
    scan.set_time(100);
    scan.observe(SAVED_ID, Some("Updated"), None);
    let WindowsClassicEvent::Added(change) = scan.next() else {
        panic!("expected an addition to the filtered view");
    };
    assert_eq!(change.device.id, SAVED_ID);
    assert_eq!(change.device.name.as_deref(), Some("Updated"));
    assert!(change.device.detail.paired);
    assert_eq!(change.provenance, WindowsClassicProvenance::WatcherChange);

    scan.observe(FAST_ID, Some("Unpaired"), Some(false));
    let WindowsClassicEvent::Added(unpaired) = scan.next() else {
        panic!("expected opt-in unpaired addition");
    };
    assert_eq!(unpaired.device.id, FAST_ID);
    assert!(!unpaired.device.detail.paired);
    assert_eq!(unpaired.provenance, WindowsClassicProvenance::WatcherChange);
}

#[test]
fn fast_identity_is_delivered_before_cutoff_while_slow_resolution_is_discarded() {
    let scan = Fixture::new(true, false);
    scan.set_time(100);
    scan.observe(SAVED_ID, Some("Missing pairing"), None);
    let delayed = scan.ingress.stamp(scan.set_time(200));
    let ready_at = scan.set_time(710);
    scan.observe(FAST_ID, Some("Ready"), Some(true));

    let (delivered, event) = scan
        .records
        .recv_timeout(TEST_WAIT)
        .unwrap_or_else(|error| panic!("{error}"));
    let Ok(WindowsClassicEvent::Added(first)) = event else {
        panic!("expected the independently ready peer");
    };
    assert_eq!(first.device.id, FAST_ID);
    assert_eq!(first.received_at, ready_at);
    assert!(first.received_at <= delivered);
    assert!(delivered < scan.epoch + WINDOW);

    scan.set_time(750);
    scan.ingress.send(Input::Device {
        stamp: delayed,
        id: SAVED_ID.into(),
        change: Change::Upsert {
            name: None,
            paired: Some(true),
        },
    });
    scan.finished();
}

#[test]
fn ready_event_cannot_begin_delivery_at_the_deadline() {
    let scan = Fixture::new(true, false);
    let cutoff = scan.epoch + WINDOW;
    // Even when the worker still has time, a callback stamped at the cutoff is ineligible.
    scan.ingress.send(Input::Device {
        stamp: scan.ingress.stamp(cutoff),
        id: SAVED_ID.into(),
        change: Change::Upsert {
            name: None,
            paired: Some(true),
        },
    });
    scan.set_time(749);
    scan.observe(FAST_ID, None, Some(true));
    let WindowsClassicEvent::Added(last) = scan.next() else {
        panic!("expected final in-window event");
    };
    assert_eq!(last.device.id, FAST_ID);
}

#[test]
fn delayed_inventory_can_supply_pairing_without_reverting_a_newer_name() {
    let scan = Fixture::new(false, true);
    let initial = scan.ingress.stamp(scan.set_time(50));
    scan.ingress.enumeration_completed(scan.set_time(60));
    assert!(matches!(
        scan.next(),
        WindowsClassicEvent::InitialEnumerationCompleted { .. }
    ));
    let changed = scan.set_time(100);
    scan.observe(SAVED_ID, Some("Newest name"), None);
    scan.ingress.send(Input::Device {
        stamp: initial,
        id: SAVED_ID.into(),
        change: Change::Upsert {
            name: Some("Cached name".into()),
            paired: Some(true),
        },
    });
    let WindowsClassicEvent::Added(peer) = scan.next() else {
        panic!("expected the resolved paired peer");
    };
    assert_eq!(peer.device.id, SAVED_ID);
    assert_eq!(peer.device.name.as_deref(), Some("Newest name"));
    assert!(peer.device.detail.paired);
    assert_eq!(peer.received_at, changed);
    assert_eq!(peer.provenance, WindowsClassicProvenance::WatcherChange);
}

#[test]
fn stale_observation_cannot_restore_a_removed_peer() {
    let scan = Fixture::new(true, false);
    scan.observe(SAVED_ID, Some("Present"), Some(true));
    assert!(matches!(scan.next(), WindowsClassicEvent::Added(_)));
    let stale = scan.ingress.stamp(scan.set_time(50));
    let removed = scan.ingress.stamp(scan.set_time(60));
    scan.ingress.send(Input::Device {
        stamp: removed,
        id: SAVED_ID.into(),
        change: Change::Removed,
    });
    assert!(matches!(scan.next(), WindowsClassicEvent::Removed(_)));

    scan.ingress.send(Input::Device {
        stamp: stale,
        id: SAVED_ID.into(),
        change: Change::Upsert {
            name: Some("Stale".into()),
            paired: Some(true),
        },
    });
    scan.observe(FAST_ID, None, Some(true));
    let WindowsClassicEvent::Added(next) = scan.next() else {
        panic!("expected only the new peer");
    };
    assert_eq!(next.device.id, FAST_ID);
}

#[test]
fn stop_waits_for_current_callback_and_fences_later_results() {
    let epoch = Instant::now();
    let options = WindowsClassicDiscoveryOptions::new(epoch + TEST_WAIT);
    let (ready, configured) = mpsc::channel();
    let (provider_done, provider_stopped) = mpsc::channel();
    let (started, active) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let callbacks = Arc::new(AtomicU64::new(0));
    let callback_count = callbacks.clone();
    let scan = WindowsClassicScan::spawn(
        options,
        move |result| {
            callback_count.fetch_add(1, Ordering::AcqRel);
            assert!(matches!(
                result,
                Ok(WindowsClassicEvent::InitialEnumerationCompleted { .. })
            ));
            assert!(started.send(()).is_ok());
            assert!(blocked.recv_timeout(TEST_WAIT).is_ok());
        },
        move |ingress| {
            assert!(ready.send(ingress).is_ok());
            Ok(StopNotice(provider_done))
        },
        move || epoch,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let ingress = configured
        .recv_timeout(TEST_WAIT)
        .unwrap_or_else(|error| panic!("{error}"));
    ingress.enumeration_completed(epoch);
    assert!(active.recv_timeout(TEST_WAIT).is_ok());
    ingress.send(Input::Device {
        stamp: ingress.stamp(epoch),
        id: SAVED_ID.into(),
        change: Change::Upsert {
            name: None,
            paired: Some(true),
        },
    });

    let gate = scan.gate.clone();
    let (stop_done, returned) = mpsc::channel();
    let stopper = thread::spawn(move || {
        scan.stop();
        assert!(stop_done.send(()).is_ok());
    });
    let until = Instant::now() + TEST_WAIT;
    while !gate.stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    assert!(matches!(
        returned.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    assert!(release.send(()).is_ok());
    assert!(returned.recv_timeout(TEST_WAIT).is_ok());
    assert!(provider_stopped.recv_timeout(TEST_WAIT).is_ok());
    assert!(stopper.join().is_ok());
    ingress.enumeration_completed(epoch);
    assert_eq!(callbacks.load(Ordering::Acquire), 1);
}

#[test]
fn can_deliver_and_stop_while_native_start_is_still_returning() {
    let epoch = Instant::now();
    let (allow_start_return, in_start) = mpsc::channel();
    let (provider_done, provider_stopped) = mpsc::channel();
    let (callback_events, records) = mpsc::channel();
    let scan = WindowsClassicScan::spawn(
        WindowsClassicDiscoveryOptions::new(epoch + TEST_WAIT),
        move |event| {
            let _ = callback_events.send(event);
        },
        move |ingress| {
            ingress.send(Input::Device {
                stamp: ingress.stamp(epoch),
                id: SAVED_ID.into(),
                change: Change::Upsert {
                    name: None,
                    paired: Some(true),
                },
            });
            assert!(in_start.recv_timeout(TEST_WAIT).is_ok());
            Ok(StopNotice(provider_done))
        },
        move || epoch,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(matches!(
        records.recv_timeout(TEST_WAIT),
        Ok(Ok(WindowsClassicEvent::Added(observation))) if observation.device.id == SAVED_ID
    ));
    scan.stop();
    assert!(matches!(
        records.recv_timeout(TEST_WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    assert!(allow_start_return.send(()).is_ok());
    assert!(provider_stopped.recv_timeout(TEST_WAIT).is_ok());
}

#[test]
fn provider_failure_is_delivered_once() {
    let scan = Fixture::new(true, true);
    scan.ingress.send(Input::End(Err(Error::new(
        ErrorCode::Io,
        "watcher aborted",
    ))));
    assert!(
        matches!(scan.records.recv_timeout(TEST_WAIT), Ok((_, Err(error))) if error.code() == ErrorCode::Io)
    );
    scan.finished();
}

#[test]
fn an_expired_window_never_starts_the_provider() {
    let epoch = Instant::now();
    let result = WindowsClassicScan::spawn(
        WindowsClassicDiscoveryOptions::new(epoch),
        |_| panic!("unexpected callback"),
        |_| -> Result<()> { panic!("unexpected provider start") },
        move || epoch,
    );
    assert!(matches!(result, Err(error) if error.code() == ErrorCode::Timeout));
}

#[test]
fn a_callback_can_stop_its_own_scan() {
    let epoch = Instant::now();
    let (to_callback, callback_handle) = mpsc::channel::<Arc<WindowsClassicScan>>();
    let (callback_done, observed) = mpsc::channel();
    let (native_done, provider_stopped) = mpsc::channel();
    let scan = WindowsClassicScan::spawn(
        WindowsClassicDiscoveryOptions::new(epoch + TEST_WAIT),
        move |_| {
            let scan = callback_handle
                .recv_timeout(TEST_WAIT)
                .unwrap_or_else(|error| panic!("{error}"));
            scan.stop();
            assert!(callback_done.send(()).is_ok());
        },
        move |ingress| {
            ingress.enumeration_completed(epoch);
            Ok(StopNotice(native_done))
        },
        move || epoch,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let scan = Arc::new(scan);
    assert!(to_callback.send(scan.clone()).is_ok());
    assert!(observed.recv_timeout(TEST_WAIT).is_ok());
    assert!(provider_stopped.recv_timeout(TEST_WAIT).is_ok());
}
