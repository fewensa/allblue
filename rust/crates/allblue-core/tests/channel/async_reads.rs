use super::*;
use futures_core::Stream;
use std::future::{poll_fn, Future};
use std::pin::{pin, Pin};
use std::task::{Context, Poll, Wake, Waker};

struct Bell(mpsc::Sender<()>);
impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

fn run<F: Future>(f: F) -> F::Output {
    let (tx, rx) = mpsc::channel();
    let waker = Waker::from(Arc::new(Bell(tx)));
    let mut f = pin!(f);
    loop {
        if let Poll::Ready(value) = f.as_mut().poll(&mut Context::from_waker(&waker)) {
            return value;
        }
        assert_eq!(rx.recv_timeout(LIMIT), Ok(()));
    }
}

pub(super) fn stream_bytes(watcher: &mut Watcher, len: usize) -> Vec<u8> {
    run(async {
        let mut bytes = vec![];
        while bytes.len() < len {
            match poll_fn(|cx| Pin::new(&mut *watcher).poll_next(cx)).await {
                Some(chunk) => bytes.extend(chunk),
                None => break,
            }
        }
        bytes
    })
}

#[test]
fn pull_timeout_cancellation_blocking_overflow_and_tail() -> Result<()> {
    let ch = AsyncChannel::from_channel(open(ChannelConfig {
        ring_capacity: 1024,
        overflow_policy: OverflowPolicy::Block,
        ..Default::default()
    })?);
    let d = ch
        .driver_as::<Driver>()
        .unwrap_or_else(|| panic!("Missing driver"));
    assert_eq!(ch.max_packet_size(), 185);
    assert_eq!(ch.state(), ConnectionState::Connected);
    let mut byte = [0];
    let (tx, _rx) = mpsc::channel();
    let waker = Waker::from(Arc::new(Bell(tx)));
    {
        let mut read = pin!(ch.read(&mut byte, None));
        assert!(read
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending());
    }
    d.sink.push_data(b"x");
    assert_eq!(run(ch.read(&mut byte, None))?, 1);
    assert_eq!(&byte, b"x");
    assert!(
        matches!(run(ch.read(&mut byte, Some(Duration::from_millis(5)))), Err(e) if e.code() == ErrorCode::Timeout)
    );
    let sink = d.sink.clone();
    let producer = thread::spawn(move || sink.push_data(&[7; 8193]));
    let mut buf = vec![0; 8193];
    run(ch.read_exact(&mut buf, LIMIT))?;
    assert_eq!(buf, vec![7; 8193]);
    producer
        .join()
        .unwrap_or_else(|_| panic!("Producer panicked"));
    run(ch.write(b"out", WriteMode::Default))?;
    assert!(ch.set_custom_flow(None).is_ok());
    d.sink.push_data(b"tail");
    run(ch.close())?;
    assert!(
        matches!(run(ch.read_exact(&mut buf, LIMIT)), Err(e) if e.code() == ErrorCode::Disconnected)
    );
    assert_eq!(run(ch.read(&mut buf, None))?, 4);
    assert_eq!(&buf[..4], b"tail");
    assert_eq!(ch.into_inner().state(), ConnectionState::Disconnected);
    Ok(())
}

#[test]
fn disconnect_wakes_every_pending_pull_and_both_streams() -> Result<()> {
    let ch = AsyncChannel::from_channel(open(Default::default())?);
    let sink = ch
        .driver_as::<Driver>()
        .unwrap_or_else(|| panic!("Missing driver"))
        .sink
        .clone();
    let mut watch = ch.watch();
    let mut state = ch.watch_state();
    let (mut a, mut b) = ([0], [0]);
    let mut a = pin!(ch.read(&mut a, None));
    let mut b = pin!(ch.read_exact(&mut b, LIMIT));
    let (tx, rx) = mpsc::channel();
    let waker = Waker::from(Arc::new(Bell(tx)));
    let mut cx = Context::from_waker(&waker);
    assert!(a.as_mut().poll(&mut cx).is_pending());
    assert!(b.as_mut().poll(&mut cx).is_pending());
    assert!(Pin::new(&mut watch).poll_next(&mut cx).is_pending());
    assert!(Pin::new(&mut state).poll_next(&mut cx).is_pending());
    sink.notify_state_changed(ConnectionState::Disconnected);
    assert_eq!(rx.try_iter().count(), 4);
    assert!(
        matches!(a.as_mut().poll(&mut cx), Poll::Ready(Err(e)) if e.code() == ErrorCode::Disconnected)
    );
    assert!(
        matches!(b.as_mut().poll(&mut cx), Poll::Ready(Err(e)) if e.code() == ErrorCode::Disconnected)
    );
    assert_eq!(Pin::new(&mut watch).poll_next(&mut cx), Poll::Ready(None));
    assert_eq!(
        Pin::new(&mut state).poll_next(&mut cx),
        Poll::Ready(Some(ConnectionState::Disconnected))
    );
    Ok(())
}

#[test]
fn cancel_cuts_off_active_and_already_scheduled_writes() -> Result<()> {
    let (active, started) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let resume = Mutex::new(resume);
    let ch = Channel::open_with(
        ChannelConfig {
            override_chunk_size: Some(1),
            ..Default::default()
        },
        |sink| {
            let mut driver = Driver::new(sink);
            driver.on_write = Some(Box::new(move |packet| {
                if packet == b"A" {
                    assert!(active.send(()).is_ok());
                    assert_eq!(
                        resume
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .recv_timeout(LIMIT),
                        Ok(())
                    );
                }
            }));
            Ok(Box::new(driver))
        },
    )?;
    let channel = AsyncChannel::from_channel(ch.clone());
    let (tx, _rx) = mpsc::channel();
    let waker = Waker::from(Arc::new(Bell(tx)));
    let mut cx = Context::from_waker(&waker);
    let mut first = pin!(channel.write_report(b"AB", WriteMode::Default, None));
    assert!(first.as_mut().poll(&mut cx).is_pending());
    assert_eq!(started.recv_timeout(LIMIT), Ok(()));
    let mut old = pin!(channel.write_report(b"old", WriteMode::Default, None));
    assert!(old.as_mut().poll(&mut cx).is_pending());
    channel.cancel_writes();
    let cancelled = run(old)?;
    assert_eq!(cancelled.outcome, WriteOutcome::Cancelled);
    assert_eq!(
        (cancelled.confirmed_bytes, cancelled.unsubmitted_bytes),
        (0, 3)
    );
    let mut new = pin!(channel.write_report(b"x", WriteMode::Default, None));
    assert!(new.as_mut().poll(&mut cx).is_pending());
    assert!(release.send(()).is_ok());
    let interrupted = run(first)?;
    assert_eq!(interrupted.outcome, WriteOutcome::Cancelled);
    assert_eq!(
        (interrupted.confirmed_bytes, interrupted.unsubmitted_bytes),
        (1, 1)
    );
    assert!(!interrupted.observes_submission);
    assert_eq!(run(new)?.outcome, WriteOutcome::Success);
    assert_eq!(
        *driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        [b"A", b"x"]
    );
    Ok(())
}
