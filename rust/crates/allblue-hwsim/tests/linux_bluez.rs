#![cfg(target_os = "linux")]

#[path = "linux_bluez/fixture.rs"]
mod fixture;

use allblue_ble::{
    backend::LinuxBluezBackend, Advertisement, BleBackend, ScanSink, Uuid, WritePropertyMode,
};
use allblue_core::{ConnectionState, Error, ErrorCode, InboundSink};
use fixture::{Device, Fixture, TestResult, ADDRESS, DEVICE};
use rustix::net::{recv, send, RecvFlags, SendFlags};
use std::sync::{atomic::Ordering, mpsc, Arc};
use std::time::Duration;
use zbus::zvariant::Value;

const WAIT: Duration = Duration::from_secs(3);
const SERVICE: Uuid = Uuid::assigned(0xff00);
const CHAR: Uuid = Uuid::assigned(0xff02);

struct Scan(mpsc::Sender<allblue_core::Result<Advertisement>>);
impl ScanSink for Scan {
    fn advertisement(&self, ad: Advertisement) {
        let _ = self.0.send(Ok(ad));
    }
    fn report_error(&self, err: Error) {
        let _ = self.0.send(Err(err));
    }
}

#[test]
fn discovery_merges_live_properties_and_releases_the_scan() -> TestResult {
    let f = Fixture::new(false)?;
    let ads = f.backend.devices()?;
    assert_eq!(ads.len(), 1);
    let initial = &ads[0];
    assert_eq!(initial.id, ADDRESS);
    assert_eq!(initial.name.as_deref(), Some("Sample device"));
    assert_eq!(initial.detail.rssi, -57);
    assert!(initial.detail.connectable);
    assert_eq!(initial.detail.service_uuids, ["ff00"]);
    assert_eq!(initial.detail.manufacturer_data, [(42, vec![1, 2, 3])]);

    let (tx, rx) = mpsc::channel();
    let scan = f.backend.start_scan(Arc::new(Scan(tx)))?;
    assert!(f.state.scanning.load(Ordering::Acquire));
    f.property(DEVICE, "org.bluez.Device1", "RSSI", Value::from(-38i16))?;
    let changed = rx.recv_timeout(WAIT)??;
    assert_eq!(changed.detail.rssi, -38);
    assert_eq!(
        changed.detail.manufacturer_data,
        initial.detail.manufacturer_data
    );
    f.bus
        .object_server()
        .at("/org/bluez/hci0/dev_other", Device(f.state.clone()))?;
    assert_eq!(rx.recv_timeout(WAIT)??.name, initial.name);
    scan.stop();
    scan.stop();
    assert!(!f.state.scanning.load(Ordering::Acquire));
    Ok(())
}

#[test]
fn absent_bus_and_powered_off_adapter_have_distinct_errors() -> TestResult {
    let absent = LinuxBluezBackend::with_bus_address("unix:path=/proc/self/allblue-missing-bus");
    assert_eq!(
        absent.devices().err().ok_or("Missing bus accepted")?.code(),
        ErrorCode::Unsupported
    );
    let f = Fixture::new(false)?;
    f.state.powered.store(false, Ordering::Release);
    let error = f
        .backend
        .devices()
        .err()
        .ok_or("Powered off adapter accepted")?;
    assert_eq!(error.code(), ErrorCode::Io);
    assert_eq!(error.message(), "Bluetooth adapter is powered off");
    f.remove_adapter()?;
    assert_eq!(
        f.backend
            .devices()
            .err()
            .ok_or("Missing adapter accepted")?
            .code(),
        ErrorCode::Unsupported
    );
    Ok(())
}

#[test]
fn fallback_keeps_first_notification_and_selects_write_type() -> TestResult {
    let f = Fixture::new(false)?;
    let link = f.backend.connect(&ADDRESS.to_ascii_lowercase(), WAIT)?;
    let services = link.services()?;
    assert_eq!(services.len(), 1);
    assert_eq!(services[0].uuid, SERVICE);
    assert_eq!(services[0].characteristics[0].uuid, CHAR);
    assert_eq!(services[0].characteristics[0].properties, 0x3e);
    assert!(services[0].characteristics[0].can_read());
    assert_eq!(link.read_characteristic(SERVICE, CHAR, WAIT)?, [1, 2, 3]);
    assert_eq!(link.read_rssi()?, -57);
    let (tx, rx) = mpsc::channel();
    link.subscribe(
        SERVICE,
        CHAR,
        Arc::new(move |b| {
            let _ = tx.send(b.to_vec());
        }),
    )?;
    assert_eq!(rx.recv_timeout(WAIT)?, [1, 7]);
    for mode in [
        WritePropertyMode::WithResponse,
        WritePropertyMode::WithoutResponse,
        WritePropertyMode::WithoutResponse,
    ] {
        assert_eq!(link.write(SERVICE, CHAR, mode, b"abc")?, 3);
    }
    assert_eq!(f.state.acquire_writes.load(Ordering::Relaxed), 1);
    assert_eq!(
        *f.state.writes.lock().unwrap_or_else(|e| e.into_inner()),
        ["request", "command", "command"].map(|kind| (kind.to_owned(), b"abc".to_vec()))
    );
    assert_eq!(link.negotiated_mtu(), 23);
    link.close()?;
    link.close()?;
    assert_eq!(f.state.stops.load(Ordering::Relaxed), 1);
    assert_eq!(f.state.disconnects.load(Ordering::Relaxed), 1);
    Ok(())
}

struct Sink {
    ready: mpsc::Sender<()>,
    lost: mpsc::Sender<()>,
}
impl InboundSink for Sink {
    fn push_data(&self, _: &[u8]) {}
    fn push_flow_control(&self, _: &[u8]) {}
    fn notify_write_ready(&self) {
        let _ = self.ready.send(());
    }
    fn notify_state_changed(&self, state: ConnectionState) {
        if state == ConnectionState::Disconnected {
            let _ = self.lost.send(());
        }
    }
    fn report_error(&self, _: Error) {}
}

#[test]
fn acquired_sockets_preserve_packets_and_wake_on_space_and_disconnect() -> TestResult {
    let f = Fixture::new(true)?;
    let link = f.backend.connect(DEVICE, WAIT)?;
    let (ready, ready_rx) = mpsc::channel();
    let (lost, lost_rx) = mpsc::channel();
    link.attach(Arc::new(Sink { ready, lost }))?;
    let (tx, rx) = mpsc::channel();
    link.subscribe(
        SERVICE,
        CHAR,
        Arc::new(move |b| {
            let _ = tx.send(b.to_vec());
        }),
    )?;
    let notify = f
        .state
        .notify
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Missing notify socket")?;
    send(&notify, b"one", SendFlags::empty())?;
    send(&notify, b"two", SendFlags::empty())?;
    assert_eq!(rx.recv_timeout(WAIT)?, b"one");
    assert_eq!(rx.recv_timeout(WAIT)?, b"two");
    assert_eq!(link.negotiated_mtu(), 185);
    let write = || link.write(SERVICE, CHAR, WritePropertyMode::WithoutResponse, b"packet");
    assert_eq!(write()?, 6);
    let peer = f
        .state
        .write
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Missing write socket")?;
    let mut buffer = [0; 32];
    let (_, n) = recv(&peer, &mut buffer[..], RecvFlags::DONTWAIT)?;
    assert_eq!(&buffer[..n], b"packet");
    while link.is_write_ready() {
        write()?;
    }
    while recv(&peer, &mut buffer[..], RecvFlags::DONTWAIT).is_ok() {}
    ready_rx.recv_timeout(WAIT)?;
    assert!(link.is_write_ready());

    let client = f
        .state
        .write_client
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Missing socket duplicate")?;
    while send(&client, b"fill", SendFlags::DONTWAIT).is_ok() {}
    drop(client);
    let blocked = link.clone();
    let (started, starting) = mpsc::channel();
    let (finished, result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = started.send(());
        let _ = finished.send(blocked.write(
            SERVICE,
            CHAR,
            WritePropertyMode::WithoutResponse,
            b"blocked",
        ));
    });
    starting.recv_timeout(WAIT)?;
    assert!(matches!(
        result.recv_timeout(Duration::from_millis(30)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    f.property(DEVICE, "org.bluez.Device1", "Connected", Value::from(false))?;
    lost_rx.recv_timeout(WAIT)?;
    assert_eq!(
        result
            .recv_timeout(WAIT)?
            .err()
            .ok_or("Blocked write succeeded")?
            .code(),
        ErrorCode::Disconnected
    );
    assert_eq!(
        write().err().ok_or("Disconnected write accepted")?.code(),
        ErrorCode::Disconnected
    );
    link.close()?;
    assert_eq!(f.state.stops.load(Ordering::Relaxed), 0);
    Ok(())
}

#[test]
fn unresolved_services_respect_the_connection_deadline() -> TestResult {
    let f = Fixture::new(false)?;
    f.state.resolved.store(false, Ordering::Release);
    let error = f
        .backend
        .connect(DEVICE, Duration::from_millis(100))
        .err()
        .ok_or("Unresolved services accepted")?;
    assert_eq!(error.code(), ErrorCode::Timeout);
    Ok(())
}

#[test]
fn acknowledged_write_releases_the_acquired_socket() -> TestResult {
    let f = Fixture::new(true)?;
    let link = f.backend.connect(DEVICE, WAIT)?;
    link.write(SERVICE, CHAR, WritePropertyMode::WithoutResponse, b"one")?;
    let peer = f
        .state
        .write
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Missing write peer")?;
    let mut buffer = [0; 8];
    let (_, n) = recv(&peer, &mut buffer[..], RecvFlags::DONTWAIT)?;
    assert_eq!(&buffer[..n], b"one");
    link.write(SERVICE, CHAR, WritePropertyMode::WithResponse, b"two")?;
    let (_, n) = recv(&peer, &mut buffer[..], RecvFlags::DONTWAIT)?;
    assert_eq!(n, 0);
    assert_eq!(
        *f.state.writes.lock().unwrap_or_else(|e| e.into_inner()),
        [("request".to_owned(), b"two".to_vec())]
    );
    link.write(SERVICE, CHAR, WritePropertyMode::WithoutResponse, b"three")?;
    assert_eq!(f.state.acquire_writes.load(Ordering::Acquire), 2);
    link.close()?;
    Ok(())
}
