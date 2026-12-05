#![cfg(windows)]

use allblue_pal::windows::{CancelToken, OwnedHandle, Win32OverlappedStream};
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{ERROR_OPERATION_ABORTED, ERROR_TIMEOUT, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND},
    System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn pipe_pair() -> Result<(File, Win32OverlappedStream), Box<dyn std::error::Error>> {
    static NEXT_PIPE: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        r"\\.\pipe\allblue-pal-{}-{}",
        std::process::id(),
        NEXT_PIPE.fetch_add(1, Ordering::Relaxed)
    );
    let wide: Vec<_> = OsStr::new(&name).encode_wide().chain([0]).collect();
    // SAFETY: wide is NUL-terminated and null selects the default security descriptor.
    let server = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            std::ptr::null(),
        )
    };
    if server == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: the successful call transferred one synchronous pipe handle.
    let writer = unsafe { File::from_raw_handle(server) };
    let reader = Win32OverlappedStream::open(name, true, false)?;
    Ok((writer, reader))
}

#[test]
fn pal_interruptible_io_wakeup() -> TestResult {
    let (_writer, reader) = pipe_pair()?;
    let cancel = CancelToken::new()?;
    let ready = std::sync::Barrier::new(2);
    thread::scope(|scope| -> TestResult {
        let signal = scope.spawn(|| -> Result<Instant, allblue_pal::PalError> {
            ready.wait();
            thread::sleep(Duration::from_millis(40));
            let sent = Instant::now();
            cancel.cancel()?;
            Ok(sent)
        });
        ready.wait();
        let result = reader.read(&mut [0], &cancel, Some(Duration::from_secs(10)));
        let returned = Instant::now();
        let sent = signal.join().map_err(|_| "cancel thread panicked")??;
        assert_eq!(
            result.err().and_then(|e| e.os_code),
            Some(ERROR_OPERATION_ABORTED as i32)
        );
        let latency = returned.duration_since(sent);
        assert!(
            latency < Duration::from_millis(10),
            "cancel took {latency:?}"
        );
        Ok(())
    })
}

#[test]
fn timed_out_read_is_drained_before_buffer_reuse() -> TestResult {
    let (mut writer, reader) = pipe_pair()?;
    let cancel = CancelToken::new()?;
    let mut buf = [0];
    let timed_out = reader.read(&mut buf, &cancel, Some(Duration::ZERO));
    assert_eq!(
        timed_out.err().and_then(|e| e.os_code),
        Some(ERROR_TIMEOUT as i32)
    );
    writer.write_all(b"x")?;
    assert_eq!(
        reader.read(&mut buf, &cancel, Some(Duration::from_secs(1)))?,
        1
    );
    assert_eq!(&buf, b"x");
    Ok(())
}

#[test]
fn rejects_both_invalid_handle_values() {
    for sentinel in [std::ptr::null_mut(), INVALID_HANDLE_VALUE] {
        // SAFETY: both sentinel values are explicitly accepted inputs and convey no ownership.
        assert!(unsafe { OwnedHandle::from_raw(sentinel) }.is_err());
    }
}

#[test]
fn output_cutoff_cancels_only_its_overlapped_write() -> TestResult {
    use allblue_pal::windows::DuplexNamedPipePair;
    use std::sync::atomic::AtomicBool;
    let pair = DuplexNamedPipePair::open()?;
    let stop = CancelToken::new()?;
    let cancelled = AtomicBool::new(false);
    let first = pair.client.write_tracked_with_cancel(
        &vec![7; 2 * 1024 * 1024],
        &stop,
        Some(Duration::from_secs(2)),
        &|| cancelled.load(Ordering::Acquire),
        &mut || cancelled.store(true, Ordering::Release),
    );
    assert_eq!(
        first.err().and_then(|error| error.os_code),
        Some(ERROR_OPERATION_ABORTED as i32)
    );
    thread::scope(|scope| -> TestResult {
        let drain = scope.spawn(|| -> Result<(), allblue_pal::PalError> {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut chunk = [0; 4096];
            loop {
                let read = pair.server.stream().read(
                    &mut chunk,
                    &stop,
                    Some(deadline.saturating_duration_since(Instant::now())),
                )?;
                assert!(read > 0);
                if chunk[read - 1] == b'X' {
                    assert!(chunk[..read - 1].iter().all(|&b| b == 7));
                    return Ok(());
                }
                assert!(chunk[..read].iter().all(|&b| b == 7));
            }
        });
        let mut calls = 0;
        assert_eq!(
            pair.client.write_tracked(
                b"X",
                &stop,
                Some(Duration::from_secs(2)),
                &AtomicBool::new(false),
                &mut || calls += 1
            )?,
            1
        );
        assert_eq!(calls, 1);
        drain.join().map_err(|_| "pipe reader panicked")??;
        Ok(())
    })
}
