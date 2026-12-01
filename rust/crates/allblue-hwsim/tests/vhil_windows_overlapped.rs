#![cfg(windows)]

use allblue_core::{ChannelConfig, ConnectionState, ErrorCode, WriteMode};
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo};
use allblue_hwsim::bus::windows_overlapped::open_channel;
use allblue_pal::{
    windows::{CancelToken, DuplexNamedPipePair},
    PalError,
};
use std::sync::{mpsc, Barrier};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    Foundation::ERROR_TIMEOUT,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(30);

fn sequence(mut state: u32, length: usize) -> Vec<u8> {
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

#[test]
fn ten_mib_each_way_with_independent_reads_and_writes() -> TestResult {
    const SIZE: usize = 10 * 1024 * 1024;
    let (channel, server) = open_channel(ChannelConfig {
        ring_capacity: SIZE,
        write_stall_timeout: Some(LIMIT),
        ..Default::default()
    })?;
    let outbound = sequence(17, SIZE);
    let inbound = sequence(31, SIZE);
    let watch = channel.open_doorbell_watcher(SIZE / 1024, None)?;
    let cancel = CancelToken::new()?;
    let start = Barrier::new(4);
    thread::scope(|scope| -> TestResult {
        let client_writer = scope.spawn(|| {
            start.wait();
            channel.write(&outbound, WriteMode::Chunked)
        });
        let server_reader = scope.spawn(|| -> Result<(), PalError> {
            start.wait();
            let mut chunk = [0; 32768];
            let mut offset = 0;
            while offset < SIZE {
                let n = server.stream().read(&mut chunk, &cancel, Some(LIMIT))?;
                assert!(n > 0);
                assert_eq!(&chunk[..n], &outbound[offset..offset + n]);
                offset += n;
            }
            Ok(())
        });
        let server_writer = scope.spawn(|| -> Result<(), PalError> {
            start.wait();
            let mut offset = 0;
            while offset < SIZE {
                let n = server.stream().write(
                    &inbound[offset..(offset + 32768).min(SIZE)],
                    &cancel,
                    Some(LIMIT),
                )?;
                assert!(n > 0);
                offset += n;
            }
            Ok(())
        });
        start.wait();
        let mut received = vec![0; SIZE];
        channel.read_exact(&mut received, LIMIT)?;
        assert!(
            received == inbound,
            "client read differs from server output"
        );
        let mut watched = vec![0; SIZE];
        assert_eq!(watch.try_read(&mut watched)?, SIZE);
        assert!(watched == inbound, "watch differs from server output");
        server_reader.join().map_err(|_| "server read panicked")??;
        server_writer
            .join()
            .map_err(|_| "server write panicked")??;
        client_writer
            .join()
            .map_err(|_| "client write panicked")??;
        assert_eq!(channel.dropped_inbound_bytes(), 0);
        server.flush()?;
        Ok(())
    })
}

#[test]
fn timed_reads_reuse_the_buffer_without_losing_racing_completions() -> TestResult {
    let DuplexNamedPipePair { client, server } = DuplexNamedPipePair::open()?;
    let cancel = CancelToken::new()?;
    let short = Some(Duration::from_millis(1));
    let bytes = sequence(113, 2048);
    let mut buffer = [0; 8];
    let mut received = Vec::new();
    let (start_tx, start_rx) = mpsc::channel();
    thread::scope(|scope| -> TestResult {
        let bursts = bytes.chunks(4);
        let pipe = server.stream();
        let token = &cancel;
        let writer = scope.spawn(move || -> Result<(), PalError> {
            if start_rx.recv_timeout(LIMIT).is_err() {
                return Err(PalError::new("reader did not start"));
            }
            for burst in bursts {
                thread::sleep(Duration::from_millis(u64::from(burst[0] % 3)));
                assert_eq!(pipe.write(burst, token, Some(LIMIT))?, burst.len());
            }
            Ok(())
        });
        let mut timeouts = 0;
        for i in 0..1000 {
            buffer.fill(0xa5);
            match client.read(&mut buffer, &cancel, short) {
                Ok(n) => {
                    assert!(n > 0);
                    assert_eq!(&buffer[..n], &bytes[received.len()..received.len() + n]);
                    received.extend_from_slice(&buffer[..n]);
                }
                Err(e) if e.os_code == Some(ERROR_TIMEOUT as i32) => {
                    timeouts += 1;
                    assert_eq!(buffer, [0xa5; 8]);
                }
                Err(e) => return Err(e.into()),
            }
            if i == 0 {
                start_tx.send(())?;
            }
        }
        assert!(timeouts > 0 && !received.is_empty());
        while received.len() < bytes.len() {
            let n = client.read(&mut buffer, &cancel, Some(LIMIT))?;
            assert!(n > 0);
            received.extend_from_slice(&buffer[..n]);
        }
        writer.join().map_err(|_| "burst writer panicked")??;
        assert_eq!(received, bytes);
        assert!(
            matches!(client.read(&mut buffer, &cancel, short), Err(e) if e.os_code == Some(ERROR_TIMEOUT as i32))
        );
        Ok(())
    })
}

#[test]
fn unplug_wakes_blocked_read_write_and_watch() -> TestResult {
    let (channel, server) = open_channel(ChannelConfig {
        write_stall_timeout: Some(LIMIT),
        ..Default::default()
    })?;
    let mut watch = channel.watch();
    let start = Barrier::new(4);
    let (done, completed) = mpsc::channel();
    let full = vec![0; 1024 * 1024];
    thread::scope(|scope| -> TestResult {
        scope.spawn(|| {
            start.wait();
            let r = channel.read(&mut [0], Some(LIMIT));
            done.send((
                Instant::now(),
                matches!(r, Err(e) if e.code() == ErrorCode::Disconnected),
            ))
            .ok();
        });
        scope.spawn(|| {
            start.wait();
            let r = channel.write(&full, WriteMode::Chunked);
            done.send((
                Instant::now(),
                matches!(r, Err(e) if e.code() == ErrorCode::Disconnected),
            ))
            .ok();
        });
        scope.spawn(|| {
            start.wait();
            let ended = watch.next().is_none() && channel.state() == ConnectionState::Disconnected;
            done.send((Instant::now(), ended)).ok();
        });
        start.wait();
        let before = completed.recv_timeout(Duration::from_millis(10));
        let unplugged = Instant::now();
        server.disconnect_pipe()?;
        drop(server);
        assert!(matches!(before, Err(mpsc::RecvTimeoutError::Timeout)));
        for _ in 0..3 {
            let (at, disconnected) = completed.recv_timeout(LIMIT)?;
            assert!(disconnected);
            assert!(at.duration_since(unplugged) < Duration::from_millis(20));
        }
        Ok(())
    })
}

#[test]
fn headless_setupapi_and_hid_enumeration() -> TestResult {
    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() == 8);
    #[cfg(target_pointer_width = "32")]
    const _: () = assert!(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() == 6);

    allblue_usb::devices(&allblue_usb::backend::WindowsUsbPrintDriver, None)?;
    allblue_serial::devices(None)?;
    ALLBlueHidDevice::devices(None::<fn(&ALLBlueHidInfo) -> bool>)?;
    Ok(())
}
