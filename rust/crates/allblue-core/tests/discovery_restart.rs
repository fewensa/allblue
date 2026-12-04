#![allow(clippy::unwrap_used)] // Test fixtures fail immediately on unexpected thread, socket or channel errors.
use allblue_core::*;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct Sink;
impl DiscoverySink for Sink {
    fn push_device(&self, _: ALLBlueDevice) {}
    fn report_error(&self, _: Error) {}
}
struct Stop {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}
impl DiscoveryBackend for Stop {
    fn stop(&self) {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
    }
}
struct Next;
impl DiscoveryBackend for Next {
    fn stop(&self) {}
}

#[test]
fn concurrent_demand_survives_teardown_and_cancelled_successor() -> Result<()> {
    let scans = DiscoverySessions::default();
    let (entered, stopping) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let first = scans.subscribe(Transport::Serial, true, Arc::new(Sink), move |_| {
        Ok(Box::new(Stop {
            entered,
            release: Mutex::new(wait),
        }))
    })?;
    let stopping_thread = std::thread::spawn(move || drop(first));
    stopping.recv_timeout(Duration::from_secs(2)).unwrap();

    let (started, starts) = mpsc::channel();
    let cancelled = started.clone();
    let skipped = scans.subscribe(Transport::Serial, true, Arc::new(Sink), move |_| {
        cancelled.send(false).unwrap();
        Ok(Box::new(Next))
    })?;
    drop(skipped);
    let next = scans.subscribe(Transport::Serial, true, Arc::new(Sink), move |_| {
        started.send(true).unwrap();
        Ok(Box::new(Next))
    })?;
    let peer = scans.subscribe(Transport::Serial, true, Arc::new(Sink), |_| {
        panic!("compatible demand must share the reserved successor")
    })?;
    assert!(matches!(starts.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.send(()).unwrap();
    stopping_thread.join().unwrap();
    assert!(starts.recv_timeout(Duration::from_secs(2)).unwrap());
    // Completion of startup races last cancellation. A watcher observes settled activity.
    drop((next, peer));
    Ok(())
}
