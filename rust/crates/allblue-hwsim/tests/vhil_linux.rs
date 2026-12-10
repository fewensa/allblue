#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

#[path = "vhil_linux/bluetooth.rs"]
mod bluetooth;
#[path = "vhil_linux/hid.rs"]
mod hid;
#[path = "vhil_linux/usb.rs"]
mod usb;

fn available(bus: &str, check: std::io::Result<()>) -> Result<bool, Box<dyn std::error::Error>> {
    match check {
        Ok(()) => Ok(true),
        Err(e)
            if std::env::var("ALLBLUE_VHIL_REQUIRE_ALL").as_deref() != Ok("1")
                && matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::PermissionDenied
                        | std::io::ErrorKind::AddrInUse
                ) =>
        {
            eprintln!("SKIP {bus}: {e}");
            Ok(false)
        }
        Err(e) => Err(format!("{bus} prerequisite: {e}").into()),
    }
}

use allblue_core::{ErrorCode, WriteMode};
use allblue_hwsim::bus::unix_pty::PtyWireHarness;
use allblue_serial::{backend::UnixTermiosBackend, SerialChannelDriver, SerialEndpoint};
use std::io::{Read, Write};
use std::thread;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(3);

#[test]
fn unix_pty_binary_trickle_watch_clear_and_unplug() -> TestResult {
    let wire = PtyWireHarness::open()?;
    let mut endpoint = SerialEndpoint::new(wire.slave_path().to_str().ok_or("invalid PTY path")?);
    endpoint.channel.ring_capacity = 1024;
    let channel = SerialChannelDriver::open(&UnixTermiosBackend, endpoint)?;
    let watch = channel.watch();
    let bytes: Vec<_> = (0..=255).collect();
    let mut received = [0; 256];
    channel.write(&bytes, WriteMode::Default)?;
    wire.master().read_exact(&mut received)?;
    assert_eq!(received.as_slice(), bytes);
    let mut master = wire.master();
    let tx = thread::scope(|scope| {
        let sender = scope.spawn(|| -> std::io::Result<()> {
            for b in &bytes {
                master.write_all(&[*b])?;
                thread::sleep(Duration::from_micros(100));
            }
            Ok(())
        });
        channel.read_exact(&mut received, LIMIT)?;
        sender.join().map_err(|_| "PTY writer panicked")??;
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    tx?;
    assert_eq!(received.as_slice(), bytes);
    assert_eq!(watch.try_read(&mut received)?, 256);
    assert_eq!(received.as_slice(), bytes);
    master.write_all(&[0xa5; 1025])?;
    let deadline = Instant::now() + LIMIT;
    while channel.dropped_inbound_bytes() == 0 {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    channel.clear_read_buffer();
    assert_eq!(channel.try_read(&mut received)?, 0);
    let mut stale = [0; 1025];
    assert_eq!(watch.try_read(&mut stale)?, 1025);
    assert_eq!(stale, [0xa5; 1025]);
    unplug(&channel, || {
        drop(wire);
        Ok(())
    })?;
    Ok(())
}

fn unplug(
    channel: &allblue_core::Channel,
    disconnect: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let (ready, armed) = std::sync::mpsc::channel();
    let (done, completed) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            let _ = ready.send(());
            let result = channel.read(&mut [0], Some(LIMIT));
            let _ = done.send((Instant::now(), result));
        });
        armed.recv_timeout(LIMIT).map_err(std::io::Error::other)?;
        assert!(matches!(
            completed.recv_timeout(Duration::from_millis(2)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        let start = Instant::now();
        disconnect()?;
        let (end, result) = completed
            .recv_timeout(LIMIT)
            .map_err(std::io::Error::other)?;
        assert!(matches!(result,Err(e) if e.code()==ErrorCode::Disconnected));
        assert!(
            end - start < Duration::from_millis(20),
            "disconnect woke reader after {:?}",
            end - start
        );
        Ok(())
    })
}
