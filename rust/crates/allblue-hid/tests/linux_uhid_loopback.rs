//! Run explicitly on a host with read/write access to uhid and its hidraw nodes.
#![cfg(all(target_os = "linux", not(target_env = "ohos")))]
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidErrorCode};
use rustix::fs::OFlags;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(5);
const DESCRIPTOR: &[u8] = &[
    0x06, 0, 0xff, 0x09, 1, 0xa1, 1, 0x85, 1, 0x75, 8, 0x95, 32, 0x09, 1, 0x81, 2, 0x09, 1, 0x91,
    2, 0x85, 2, 0x95, 16, 0x09, 2, 0xb1, 2, 0xc0,
];

fn event(file: &File, kind: u32, body: &[u8]) -> io::Result<()> {
    let mut packet = kind.to_ne_bytes().to_vec();
    packet.extend_from_slice(body);
    if (&*file).write(&packet)? != packet.len() {
        return Err(io::Error::other("short UHID write"));
    }
    Ok(())
}

fn next_event(file: &File, kind: u32) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + LIMIT;
    let mut packet = [0; 4380];
    while Instant::now() < deadline {
        match (&*file).read(&mut packet) {
            Ok(n) if n >= 4 && packet[..4] == kind.to_ne_bytes() => {
                return Ok(packet[4..n].to_vec())
            }
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "expected UHID event",
    ))
}

#[test]
#[ignore = "requires read/write access to /dev/uhid and the newly created hidraw node"]
fn kernel_report_round_trip_and_unplug() -> Result<(), Box<dyn std::error::Error>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open("/dev/uhid")?;
    let serial = format!("allblue-test-{}", std::process::id());
    let mut create = vec![0; 276];
    create[..12].copy_from_slice(b"ALLBlue test");
    create[192..192 + serial.len()].copy_from_slice(serial.as_bytes());
    create[256..258].copy_from_slice(&(DESCRIPTOR.len() as u16).to_ne_bytes());
    create[258..260].copy_from_slice(&3u16.to_ne_bytes());
    create[260..264].copy_from_slice(&0x1209u32.to_ne_bytes());
    create[264..268].copy_from_slice(&0x1414u32.to_ne_bytes());
    create.extend_from_slice(DESCRIPTOR);
    event(&file, 11, &create)?;

    let deadline = Instant::now() + LIMIT;
    let device = loop {
        let list = ALLBlueHidDevice::devices(Some(|d: &ALLBlueHidInfo| {
            d.serial_number.as_deref() == Some(&serial)
        }))?;
        if let Some(info) = list.first() {
            match ALLBlueHidDevice::open(info) {
                Ok(d) => break d,
                Err(e) if e.code == HidErrorCode::NotFound && Instant::now() < deadline => (),
                Err(e) => return Err(e.into()),
            }
        }
        if Instant::now() >= deadline {
            return Err("virtual HID device did not appear".into());
        }
        thread::sleep(Duration::from_millis(10));
    };
    let mut watcher = device.watch_input_reports();
    let mut input = 33u16.to_ne_bytes().to_vec();
    input.push(1);
    input.extend_from_slice(&[0x41; 32]);
    event(&file, 12, &input)?;
    let mut bytes = [0; 32];
    assert_eq!(device.read_input_report(&mut bytes, Some(LIMIT))?, (1, 32));
    assert_eq!(bytes, [0x41; 32]);
    let report = watcher.next().ok_or("watcher ended early")?;
    assert_eq!(report.report_id, 1);
    assert_eq!(*report.payload, bytes);
    let delayed = device.prepare_output_write();
    device.cancel_writes();
    let cancelled = delayed.execute(1, &[0x11; 32], None);
    assert_eq!(
        cancelled.error.map(|e| e.code),
        Some(HidErrorCode::Cancelled)
    );
    assert_eq!(cancelled.unsubmitted_bytes, 32);
    let notifications = std::sync::atomic::AtomicUsize::new(0);
    let report = device.write_output_report_with(
        1,
        &[0x42; 32],
        Some(&|| {
            notifications.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }),
    );
    assert!(report.error.is_none());
    assert_eq!(
        report.confirmation,
        allblue_hid::HidWriteConfirmation::OsAccepted
    );
    assert_eq!(report.confirmed_bytes, 32);
    assert_eq!(notifications.into_inner(), 1);
    let output = next_event(&file, 6)?;
    assert_eq!(output[0], 1);
    assert_eq!(output[1..33], [0x42; 32]);

    let responder = file.try_clone()?;
    let response = thread::spawn(move || -> io::Result<()> {
        let set = next_event(&responder, 13)?;
        assert_eq!(&set[4..6], &[2, 0]);
        assert_eq!(set[8], 2);
        assert_eq!(&set[9..25], &[0x43; 16]);
        let mut reply = set[..4].to_vec();
        reply.extend_from_slice(&0u16.to_ne_bytes());
        event(&responder, 14, &reply)?;
        let get = next_event(&responder, 9)?;
        assert_eq!(&get[4..6], &[2, 0]);
        let mut reply = get[..4].to_vec();
        reply.extend_from_slice(&0u16.to_ne_bytes());
        reply.extend_from_slice(&17u16.to_ne_bytes());
        reply.push(2);
        reply.extend_from_slice(&[0x44; 16]);
        event(&responder, 10, &reply)
    });
    device.send_feature_report(2, &[0x43; 16])?;
    assert_eq!(device.get_feature_report(2, &mut bytes)?, 16);
    assert_eq!(&bytes[..16], &[0x44; 16]);
    response.join().map_err(|_| "UHID responder panicked")??;

    let blocked = device.clone();
    let (send, recv) = mpsc::channel();
    thread::spawn(move || {
        let _ = send.send(blocked.read_input_report(&mut [0; 32], Some(LIMIT)));
    });
    event(&file, 1, &[])?;
    assert!(matches!(recv.recv_timeout(LIMIT)?,Err(e) if e.code == HidErrorCode::Disconnected));
    assert!(watcher.next().is_none());
    device.close()?;
    Ok(())
}
