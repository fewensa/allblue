#![allow(clippy::unwrap_used)] // Test fixtures fail immediately on unexpected thread, socket or channel errors.
use allblue_core::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

#[derive(Default)]
struct Consumer {
    errors: AtomicUsize,
    complete: AtomicUsize,
}
impl DiscoverySink for Consumer {
    fn push_device(&self, _: ALLBlueDevice) {}
    fn complete(&self) {
        self.complete.fetch_add(1, Ordering::SeqCst);
    }
    fn report_error(&self, _: Error) {
        self.errors.fetch_add(1, Ordering::SeqCst);
    }
}
struct Stop(Arc<AtomicUsize>);
impl DiscoveryBackend for Stop {
    fn stop(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn shared_scan_current_first_completion_failure_and_last_release() -> Result<()> {
    let scans = DiscoverySessions::default();
    let changes = DiscoveryStateWatcher::open(Transport::All);
    let stops = Arc::new(AtomicUsize::new(0));
    let consumer = Arc::new(Consumer::default());
    let saved = Arc::new(Mutex::new(None));
    let create = || {
        let saved = saved.clone();
        let stops = stops.clone();
        move |sink| {
            *saved.lock().unwrap() = Some(sink);
            Ok(Box::new(Stop(stops.clone())) as Box<dyn DiscoveryBackend>)
        }
    };
    assert_eq!(changes.try_next(), Some(false));
    let a = scans.subscribe(Transport::Ble, true, consumer.clone(), create())?;
    let b = scans.subscribe(Transport::Ble, true, consumer.clone(), |_| {
        panic!("duplicate scan")
    })?;
    let old = saved.lock().unwrap().take().unwrap();
    let late = DiscoveryStateWatcher::open(Transport::Ble);
    assert_eq!(late.try_next(), Some(true));
    a.stop();
    assert!(is_discovering(Transport::Ble));
    assert_eq!(stops.load(Ordering::SeqCst), 0);
    b.stop();
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    let c = scans.subscribe(Transport::Ble, true, consumer.clone(), create())?;
    old.complete();
    assert!(is_discovering(Transport::Ble));
    saved.lock().unwrap().take().unwrap().complete();
    assert!(!is_discovering(Transport::Ble));
    let d = scans.subscribe(Transport::Ble, true, consumer.clone(), create())?;
    saved
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .report_error(Error::disconnected());
    assert_eq!(consumer.complete.load(Ordering::SeqCst), 1);
    assert_eq!(consumer.errors.load(Ordering::SeqCst), 1);
    drop((a, b, c, d));
    assert_eq!(stops.load(Ordering::SeqCst), 3);
    for expected in [true, false, true, false, true, false] {
        assert_eq!(changes.try_next(), Some(expected));
    }
    assert_eq!(changes.try_next(), None);
    let e = scans.subscribe(Transport::Ble, true, consumer, move |s| {
        s.complete();
        Ok(Box::new(Stop(stops)))
    })?;
    assert!(!is_discovering(Transport::Ble));
    drop(e);
    Ok(())
}
