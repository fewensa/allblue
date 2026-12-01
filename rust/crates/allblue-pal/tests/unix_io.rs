#![cfg(unix)]

use allblue_pal::unix::{
    poll_fd_interruptible, set_nonblocking, BorrowedDeviceFd, PollOutcome, WakePipe,
};
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn pal_interruptible_io_wakeup() -> TestResult {
    let (device, _peer) = UnixStream::pair()?;
    let wake = WakePipe::new()?;
    let ready = std::sync::Barrier::new(2);
    thread::scope(|scope| -> TestResult {
        let signal = scope.spawn(|| -> Result<Instant, allblue_pal::PalError> {
            ready.wait();
            thread::sleep(Duration::from_millis(40));
            let sent = Instant::now();
            wake.wake()?;
            Ok(sent)
        });
        ready.wait();
        let result = poll_fd_interruptible(
            device.as_fd(),
            wake.read_fd(),
            libc::POLLIN,
            Some(Instant::now() + Duration::from_secs(10)),
        )?;
        let returned = Instant::now();
        let sent = signal.join().map_err(|_| "wake thread panicked")??;
        assert_eq!(result, PollOutcome::Woken);
        let latency = returned.duration_since(sent);
        assert!(latency < Duration::from_millis(10), "wake took {latency:?}");
        eprintln!("wake latency {latency:?}");
        Ok(())
    })
}

#[test]
fn wakes_coalesce_and_drain_restores_device_polling() -> TestResult {
    let (device, mut peer) = UnixStream::pair()?;
    let wake = WakePipe::new()?;
    let poll = || {
        poll_fd_interruptible(
            device.as_fd(),
            wake.read_fd(),
            libc::POLLIN,
            Some(Instant::now()),
        )
    };
    wake.drain()?;
    assert_eq!(poll()?, PollOutcome::TimedOut);
    wake.wake()?;
    wake.wake()?;
    peer.write_all(&[1])?;
    assert_eq!(poll()?, PollOutcome::Woken);
    wake.drain()?;
    wake.drain()?;
    assert_eq!(poll()?, PollOutcome::Ready(libc::POLLIN));
    Ok(())
}

#[test]
fn duplicate_survives_original_and_nonblocking_preserves_status_flags() -> TestResult {
    let (mut original, mut peer) = UnixStream::pair()?;
    let borrowed = BorrowedDeviceFd::borrow(original.as_fd());
    assert_eq!(borrowed.as_fd().as_raw_fd(), original.as_raw_fd());
    let duplicate = BorrowedDeviceFd::duplicate(borrowed.as_fd())?;
    assert_ne!(duplicate.as_fd().as_raw_fd(), original.as_raw_fd());
    set_nonblocking(duplicate.as_fd(), true)?;
    assert_eq!(
        original.read(&mut [0]).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::WouldBlock)
    );
    set_nonblocking(duplicate.as_fd(), false)?;
    drop(original);
    peer.write_all(b"x")?;
    let mut device = UnixStream::from(duplicate.as_fd().try_clone_to_owned()?);
    let mut byte = [0];
    device.read_exact(&mut byte)?;
    assert_eq!(&byte, b"x");
    Ok(())
}
