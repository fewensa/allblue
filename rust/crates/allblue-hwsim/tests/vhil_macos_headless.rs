#![cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]

use allblue_core::{ErrorCode, WriteMode};
use allblue_hwsim::bus::unix_pty::PtyWireHarness;
use allblue_serial::{backend::UnixTermiosBackend, SerialChannelDriver, SerialEndpoint};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(3);

#[test]
fn raw_pty_transfers_all_bytes_and_wakes_on_hangup() -> TestResult {
    let wire = PtyWireHarness::open()?;
    let mut endpoint = SerialEndpoint::new(wire.slave_path().to_str().ok_or("invalid PTY path")?);
    endpoint.channel.ring_capacity = 1024;
    let channel = SerialChannelDriver::open(&UnixTermiosBackend, endpoint)?;
    let watch = channel.watch();
    let mut master = wire.master();
    master.write_all(&[0x5a; 1025])?;
    let deadline = Instant::now() + LIMIT;
    while channel.dropped_inbound_bytes() == 0 {
        assert!(Instant::now() < deadline, "PTY data did not fill the ring");
        thread::yield_now();
    }
    channel.clear_read_buffer();
    assert_eq!(channel.try_read(&mut [0])?, 0);
    let mut stale = [0; 1025];
    assert_eq!(watch.try_read(&mut stale)?, stale.len());
    assert_eq!(stale, [0x5a; 1025]);

    let bytes: Vec<u8> = (0..=255).collect();
    let mut out = [0; 256];
    channel.write(&bytes, WriteMode::Chunked)?;
    master.read_exact(&mut out)?;
    assert_eq!(out.as_slice(), bytes);
    thread::scope(|scope| -> TestResult {
        let writer = scope.spawn(|| -> std::io::Result<()> {
            for b in &bytes {
                master.write_all(&[*b])?;
            }
            Ok(())
        });
        channel.read_exact(&mut out, LIMIT)?;
        writer.join().map_err(|_| "PTY writer panicked")??;
        Ok(())
    })?;
    assert_eq!(out.as_slice(), bytes);
    assert_eq!(watch.try_read(&mut out)?, bytes.len());
    assert_eq!(out.as_slice(), bytes);

    let (done, completed) = mpsc::channel();
    thread::scope(|scope| -> TestResult {
        scope.spawn(|| {
            let r = channel.read(&mut [0], Some(LIMIT));
            let _ = done.send((Instant::now(), r));
        });
        assert!(matches!(
            completed.recv_timeout(Duration::from_millis(5)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        let start = Instant::now();
        drop(wire);
        let (at, result) = completed.recv_timeout(LIMIT)?;
        assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
        assert!(at.duration_since(start) < Duration::from_millis(20));
        Ok(())
    })
}

#[test]
fn custom_baud_rates_reach_the_kernel() -> TestResult {
    for baud in [250_000, 921_600, 1_000_000] {
        let wire = PtyWireHarness::open()?;
        let mut endpoint =
            SerialEndpoint::new(wire.slave_path().to_str().ok_or("invalid PTY path")?);
        endpoint.baud_rate = baud;
        match SerialChannelDriver::open(&UnixTermiosBackend, endpoint) {
            Ok(channel) => {
                channel.write(b"baud", WriteMode::Default)?;
                let mut out = [0; 4];
                wire.master().read_exact(&mut out)?;
                assert_eq!(&out, b"baud");
            }
            // Darwin PTYs lack the IOSerialFamily baud-rate ioctl of a physical UART.
            #[cfg(target_os = "macos")]
            Err(e) if e.os_error() == Some(libc::ENOTTY) => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn headless_framework_enumeration_completes() -> TestResult {
    use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidErrorCode};
    let (done, completed) = mpsc::channel();
    thread::spawn(move || {
        for result in [
            allblue_ble::devices(&allblue_ble::backend::default_backend(), None),
            allblue_classic::devices(&allblue_classic::backend::NativeBackend, None),
            allblue_usb::devices(&allblue_usb::backend::NativeUsbBackend, None),
        ] {
            if let Err(e) = result {
                assert!(
                    matches!(e.code(), ErrorCode::Unsupported | ErrorCode::Permission),
                    "{e}"
                );
            }
        }
        if let Err(e) = ALLBlueHidDevice::devices(None::<fn(&ALLBlueHidInfo) -> bool>) {
            assert!(
                matches!(e.code, HidErrorCode::Unsupported | HidErrorCode::Permission),
                "{e}"
            );
        }
        let _ = done.send(());
    });
    completed.recv_timeout(Duration::from_secs(30))?;
    Ok(())
}
