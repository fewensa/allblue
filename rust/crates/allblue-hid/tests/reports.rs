use allblue_hid::{backend::mock::MockHidBackend, HidErrorCode, HidResult};
use futures_core::Stream;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{mpsc, Arc, Barrier};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

#[test]
fn three_discrete_reports_reach_each_watcher_and_pull_reader() -> HidResult<()> {
    let (backend, device) = MockHidBackend::pair(None);
    let mut a = device.watch_input_reports();
    let mut b = device.watch_input_reports();
    for (id, byte) in [(1, 0), (2, 2), (1, 255)] {
        backend.input(id, &[byte; 16])?;
    }
    for (id, byte) in [(1, 0), (2, 2), (1, 255)] {
        let mut bytes = [0; 64];
        assert_eq!(
            device.read_input_report(&mut bytes, Some(Duration::ZERO))?,
            (id, 16)
        );
        assert_eq!(&bytes[..16], &[byte; 16]);
        for w in [&mut a, &mut b] {
            let report = w
                .next()
                .ok_or_else(|| std::io::Error::other("watcher ended early"))?;
            assert_eq!(report.report_id, id);
            assert_eq!(&*report.payload, &[byte; 16]);
        }
    }
    Ok(())
}

#[test]
fn independent_overflow_and_retry() -> HidResult<()> {
    let (backend, device) = MockHidBackend::pair(NonZeroUsize::new(2));
    let mut slow = device.watch_input_reports();
    for id in 1..=4 {
        backend.input(id, &[id; 2])?;
    }
    assert!(
        matches!(device.read_input_report(&mut [0],None),Err(e) if e.code == HidErrorCode::PacketTooBig)
    );
    assert_eq!(device.read_input_report(&mut [0; 2], None)?, (3, 2));
    device.clear_read_buffer()?;
    assert_eq!(slow.next().map(|r| r.report_id), Some(3));
    assert_eq!(slow.next().map(|r| r.report_id), Some(4));
    assert!(
        matches!(device.read_input_report(&mut [],Some(Duration::from_millis(1))),Err(e) if e.code == HidErrorCode::Timeout)
    );
    Ok(())
}

#[test]
fn input_output_and_features_preserve_bytes_and_device_isolation() -> HidResult<()> {
    let (backend, d) = MockHidBackend::pair(None);
    let (_other, isolated) = MockHidBackend::pair(None);
    for id in [0, 1, 255] {
        let data = [id, 0, 255];
        assert_eq!(d.write_output_report(id, &data)?, 3);
        assert!(backend
            .take_output()
            .is_some_and(|r| r.report_id == id && *r.payload == data));
        d.send_feature_report(id, &data)?;
        let mut dest = [0; 4];
        assert_eq!(d.get_feature_report(id, &mut dest)?, 3);
        assert_eq!(dest[..3], data);
        assert!(isolated.get_feature_report(id, &mut dest).is_err());
    }
    Ok(())
}

#[test]
fn blocking_readers_and_watchers_finish_on_close_and_unplug(
) -> Result<(), Box<dyn std::error::Error>> {
    for unplug in [false, true] {
        let (backend, device) = MockHidBackend::pair(None);
        let start = Arc::new(Barrier::new(4));
        let (sent, done) = mpsc::channel();
        for _ in 0..2 {
            let d = device.clone();
            let start = start.clone();
            let sent = sent.clone();
            thread::spawn(move || {
                start.wait();
                let _ = sent.send(matches!(d.read_input_report(&mut [],None),Err(e) if e.code == HidErrorCode::Disconnected));
            });
        }
        let mut watcher = device.watch_input_reports();
        let ready = start.clone();
        thread::spawn(move || {
            ready.wait();
            let _ = sent.send(watcher.next().is_none());
        });
        start.wait();
        if unplug {
            backend.disconnect();
        } else {
            device.close()?;
        }
        for _ in 0..3 {
            assert!(done.recv_timeout(Duration::from_secs(2))?);
        }
        assert!(device.watch_input_reports().next().is_none());
        assert!(device.write_output_report(0, &[]).is_err());
        device.close()?;
    }
    Ok(())
}

struct Signal(mpsc::Sender<()>);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

#[test]
fn stream_wakes_for_input_and_last_handle_drop() -> Result<(), Box<dyn std::error::Error>> {
    let (backend, d) = MockHidBackend::pair(None);
    let mut watcher = d.watch_input_reports();
    let (tx, rx) = mpsc::channel();
    let waker = Waker::from(Arc::new(Signal(tx)));
    let mut cx = Context::from_waker(&waker);
    assert!(Pin::new(&mut watcher).poll_next(&mut cx).is_pending());
    backend.input(0, &[0, 9])?;
    rx.recv_timeout(Duration::from_secs(2))?;
    assert!(
        matches!(Pin::new(&mut watcher).poll_next(&mut cx),Poll::Ready(Some(r)) if r.report_id == 0 && *r.payload == [0,9])
    );
    assert!(Pin::new(&mut watcher).poll_next(&mut cx).is_pending());
    drop(d);
    rx.recv_timeout(Duration::from_secs(2))?;
    assert!(matches!(
        Pin::new(&mut watcher).poll_next(&mut cx),
        Poll::Ready(None)
    ));
    Ok(())
}
