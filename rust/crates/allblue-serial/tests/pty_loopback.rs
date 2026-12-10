#![cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use allblue_core::{Channel, ConnectionState, ErrorCode, WriteMode};
use allblue_pal::unix::{poll_fd_interruptible, PollOutcome, WakePipe};
use allblue_serial::{backend::UnixTermiosBackend, SerialChannelDriver, SerialEndpoint};
use nix::{pty::openpty, unistd::ttyname};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(2);
const CLOSE: Duration = Duration::from_millis(20);

fn pair(baud: u32) -> TestResult<(File, Channel, String)> {
    pair_with_policy(baud, allblue_core::OverflowPolicy::TransportDefault)
}

fn pair_with_policy(
    baud: u32,
    policy: allblue_core::OverflowPolicy,
) -> TestResult<(File, Channel, String)> {
    let pty = openpty(None, None)?;
    let path = ttyname(&pty.slave)?
        .into_os_string()
        .into_string()
        .map_err(|_| "Invalid tty path")?;
    let mut endpoint = SerialEndpoint::new(&path);
    endpoint.baud_rate = baud;
    endpoint.channel.ring_capacity = 1024;
    endpoint.channel.overflow_policy = policy;
    let channel = SerialChannelDriver::open(&UnixTermiosBackend, endpoint)?;
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    assert_eq!(rustix::termios::tcgetattr(&pty.slave)?.output_speed(), baud);
    Ok((pty.master.into(), channel, path))
}

#[test]
fn binary_transparency_all_256_bytes_both_directions() -> TestResult {
    let (mut master, ch, _) = pair(115200)?;
    let bytes = (0..=255).collect::<Vec<u8>>();
    master.write_all(&bytes)?;
    let mut received = [0; 256];
    ch.read_exact(&mut received, LIMIT)?;
    assert_eq!(received.as_slice(), bytes);
    ch.write(&bytes, WriteMode::Default)?;
    let deadline = Instant::now() + LIMIT;
    let wake = WakePipe::new()?;
    let mut count = 0;
    while count < received.len() {
        assert!(matches!(
            poll_fd_interruptible(master.as_fd(), wake.read_fd(), libc::POLLIN, Some(deadline))?,
            PollOutcome::Ready(_)
        ));
        let n = master.read(&mut received[count..])?;
        assert_ne!(n, 0);
        count += n;
    }
    assert_eq!(received.as_slice(), bytes);
    ch.close()?;
    Ok(())
}

#[test]
fn fragmented_tee_and_clear() -> TestResult {
    let (mut master, ch, _) = pair(115200)?;
    let watcher = ch.watch();
    let frame: Vec<u8> = (0..=255).cycle().take(1024).collect();
    let sender = frame.clone();
    let worker = thread::spawn(move || -> std::io::Result<File> {
        let mut bytes = sender.as_slice();
        for size in [1, 7, 63].into_iter().cycle() {
            if bytes.is_empty() {
                break;
            }
            let (part, remaining) = bytes.split_at(size.min(bytes.len()));
            master.write_all(part)?;
            bytes = remaining;
            thread::sleep(Duration::from_millis(2));
        }
        Ok(master)
    });
    let mut ring = vec![0; frame.len()];
    ch.read_exact(&mut ring, LIMIT)?;
    assert_eq!(ring, frame);
    let mut broadcast = vec![0; frame.len()];
    assert_eq!(watcher.try_read(&mut broadcast)?, frame.len());
    assert_eq!(broadcast, frame);
    let mut master = worker.join().map_err(|_| "Fragment writer panicked")??;

    // One byte of overflow acknowledges that the entire stale frame reached the ring.
    let stale = [0xa5; 1025];
    master.write_all(&stale)?;
    let end = Instant::now() + LIMIT;
    while ch.dropped_inbound_bytes() == 0 {
        assert!(Instant::now() < end);
        thread::yield_now();
    }
    ch.clear_read_buffer();
    assert_eq!(ch.try_read(&mut ring)?, 0);
    let mut observed = [0; 1025];
    assert_eq!(watcher.try_read(&mut observed)?, stale.len());
    assert_eq!(observed, stale);
    master.write_all(b"OK")?;
    let mut fresh = [0; 2];
    ch.read_exact(&mut fresh, LIMIT)?;
    assert_eq!(&fresh, b"OK");
    Ok(())
}

fn wake_test(unplug: bool) -> TestResult {
    let (master, ch, _) = pair(115200)?;
    let reader = ch.clone();
    let mut watcher = ch.watch();
    let (armed, armed_rx) = mpsc::channel();
    let (finished, rx) = mpsc::channel();
    let watch_finished = finished.clone();
    let watch_armed = armed.clone();
    let watch = thread::spawn(move || {
        let _ = watch_armed.send(());
        let done = watcher.next().is_none();
        let _ = watch_finished.send((Instant::now(), done));
    });
    let read = thread::spawn(move || {
        let _ = armed.send(());
        let result = reader.read(&mut [0; 1], Some(Duration::from_secs(30)));
        let done = matches!(result,Err(e) if e.code() == ErrorCode::Disconnected);
        let _ = finished.send((Instant::now(), done));
    });
    armed_rx.recv_timeout(LIMIT)?;
    armed_rx.recv_timeout(LIMIT)?;
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(2)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    let start = Instant::now();
    if unplug {
        drop(master);
    } else {
        ch.close()?;
        assert!(
            start.elapsed() < CLOSE,
            "Idle port close took {:?}",
            start.elapsed()
        );
    }
    for _ in 0..2 {
        let (end, done) = rx.recv_timeout(LIMIT)?;
        assert!(done);
        assert!(end - start < CLOSE, "Waiter woke after {:?}", end - start);
    }
    assert_eq!(ch.state(), ConnectionState::Disconnected);
    // PTY hangup supplies no evidence about the state of a remote UART.
    let kind = if unplug {
        allblue_core::DisconnectKind::Unknown
    } else {
        allblue_core::DisconnectKind::LocalClose
    };
    assert_eq!(ch.disconnect_reason().map(|r| r.kind), Some(kind));
    read.join().map_err(|_| "Read waiter panicked")?;
    watch.join().map_err(|_| "Watch waiter panicked")?;
    Ok(())
}
#[test]
fn idle_close_wakes_readers_under_20_ms() -> TestResult {
    wake_test(false)
}
#[test]
fn hangup_wakes_readers_under_20_ms() -> TestResult {
    wake_test(true)
}

#[test]
fn exclusive_open_idle_timeout_and_reopen() -> TestResult {
    let (_master, ch, path) = pair(115200)?;
    let duplicate = SerialChannelDriver::open(&UnixTermiosBackend, SerialEndpoint::new(&path));
    assert!(matches!(duplicate,Err(e) if e.code()==ErrorCode::Busy));
    let start = Instant::now();
    let result = ch.read(&mut [0; 1], Some(Duration::from_millis(80)));
    assert!(matches!(result,Err(e) if e.code()==ErrorCode::Timeout));
    assert!((Duration::from_millis(80)..Duration::from_millis(500)).contains(&start.elapsed()));
    ch.close()?;
    SerialChannelDriver::open(&UnixTermiosBackend, SerialEndpoint::new(&path))?.close()?;
    Ok(())
}
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
#[test]
fn custom_baud_round_trip() -> TestResult {
    let (_master, ch, _) = pair(250000)?;
    ch.close()?;
    Ok(())
}
#[test]
fn close_interrupts_backpressured_write() -> TestResult {
    let (master, ch, _) = pair(115200)?;
    let writer = ch.clone();
    let (finished, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let written = writer.write(&vec![0; 4 * 1024 * 1024], WriteMode::Default);
        let _ = finished.send(written);
    });
    let wake = WakePipe::new()?;
    assert!(matches!(
        poll_fd_interruptible(
            master.as_fd(),
            wake.read_fd(),
            libc::POLLIN,
            Some(Instant::now() + LIMIT)
        )?,
        PollOutcome::Ready(_)
    ));
    // Leave the master unread so the slave output queue fills.
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(5)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    ch.close()?;
    assert!(matches!(rx.recv_timeout(LIMIT)?,Err(e) if e.code() == ErrorCode::Disconnected));
    worker.join().map_err(|_| "Write waiter panicked")?;
    Ok(())
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
#[test]
fn native_selector_routes_paths_and_prefers_an_explicit_descriptor() -> TestResult {
    use allblue_serial::backend::serial_backend;
    let pty = openpty(None, None)?;
    let path = ttyname(&pty.slave)?;
    let mut ep = SerialEndpoint::new(path.to_string_lossy());
    SerialChannelDriver::open(serial_backend(&ep), ep.clone())?.close()?;
    ep.android_fd = Some(std::os::fd::AsRawFd::as_raw_fd(&pty.slave));
    assert_eq!(
        SerialChannelDriver::open(serial_backend(&ep), ep)
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    Ok(())
}

#[test]
fn watch_only_serial_receives_eight_times_the_pull_capacity() -> TestResult {
    use allblue_core::OverflowPolicy;
    for policy in [OverflowPolicy::TransportDefault, OverflowPolicy::Block] {
        let (mut master, ch, _) = pair_with_policy(115200, policy)?;
        let watcher = ch.watch();
        for n in 0..8 {
            let frame = [n; 1024];
            master.write_all(&frame)?;
            let deadline = Instant::now() + LIMIT;
            let mut observed = [0; 1024];
            let mut offset = 0;
            while offset < observed.len() {
                offset += watcher.try_read(&mut observed[offset..])?;
                assert!(
                    Instant::now() < deadline,
                    "serial watcher stalled at frame {n} with {policy:?}"
                );
                thread::yield_now();
            }
            assert_eq!(frame, observed);
        }
        let mut history = [0; 1024];
        ch.read_exact(&mut history, LIMIT)?;
        // The watcher is published just before the same data enters the pull ring.
        assert!(history.iter().all(|n| (6..=7).contains(n)));
        ch.close()?;
    }
    Ok(())
}

#[test]
fn cancelling_a_pressured_serial_write_preserves_the_accepted_prefix() -> TestResult {
    use allblue_core::{WriteConfirmation, WriteOutcome};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut peer, ch, _) = pair(115200)?;
    let writer = ch.clone();
    let (complete, result) = mpsc::channel();
    const LEN: usize = 2 * 1024 * 1024;
    let worker = thread::spawn(move || {
        let calls = AtomicUsize::new(0);
        let report = writer.write_report_with(
            &vec![0x6a; LEN],
            WriteMode::Default,
            Some(&|| {
                calls.fetch_add(1, Ordering::Relaxed);
            }),
        );
        complete.send((report, calls.into_inner())).is_ok()
    });
    let wake = WakePipe::new()?;
    assert!(matches!(
        poll_fd_interruptible(
            peer.as_fd(),
            wake.read_fd(),
            libc::POLLIN,
            Some(Instant::now() + LIMIT)
        )?,
        PollOutcome::Ready(_)
    ));
    // Keep the accepted bytes in the small tty queue while the writer waits on POLLOUT.
    assert!(matches!(
        result.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    ch.cancel_writes();
    let (report, calls) = result.recv_timeout(LIMIT)?;
    assert!(worker.join().map_err(|_| "serial writer panicked")?);
    assert_eq!(report.outcome, WriteOutcome::Cancelled);
    assert_eq!(report.confirmation, WriteConfirmation::OsAccepted);
    assert_eq!(report.submitted_unknown_bytes, Some(0));
    assert_eq!(calls, 0);
    assert!((1..LEN).contains(&report.confirmed_bytes));
    assert_eq!(report.unsubmitted_bytes, LEN - report.confirmed_bytes);
    let mut prefix = vec![0; report.confirmed_bytes];
    peer.read_exact(&mut prefix)?;
    assert!(prefix.iter().all(|&b| b == 0x6a));
    let calls = AtomicUsize::new(0);
    let fresh = ch.write_report_with(
        b"X",
        WriteMode::Default,
        Some(&|| {
            calls.fetch_add(1, Ordering::Relaxed);
        }),
    );
    assert_eq!(fresh.outcome, WriteOutcome::Success);
    assert_eq!(calls.into_inner(), 1);
    let mut marker = [0];
    peer.read_exact(&mut marker)?;
    assert_eq!(&marker, b"X");
    Ok(())
}
