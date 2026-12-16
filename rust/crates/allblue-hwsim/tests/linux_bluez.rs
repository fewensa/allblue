#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

#[path = "linux_bluez/fixture.rs"]
mod fixture;
#[path = "linux_bluez/observation.rs"]
mod observation;

use allblue_ble::{
    backend::LinuxBluezBackend, Advertisement, BleBackend, ScanSink, Uuid, WritePropertyMode,
};
use allblue_core::{
    ConnectionState, DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink,
};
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
    assert_eq!(f.backend.adapter_state()?, allblue_ble::BleAdapterState::On);
    let initial = &ads[0];
    assert_eq!(initial.id, ADDRESS);
    assert_eq!(initial.name.as_deref(), Some("Sample device"));
    assert_eq!(initial.detail.rssi, -57);
    assert_eq!(initial.detail.address.as_deref(), Some(ADDRESS));
    assert_eq!(initial.detail.service_data, [("180f".into(), vec![0, 100])]);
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
    assert_eq!(
        f.backend.adapter_state()?,
        allblue_ble::BleAdapterState::Off
    );
    let error = f
        .backend
        .devices()
        .err()
        .ok_or("Powered off adapter accepted")?;
    assert_eq!(error.code(), ErrorCode::Io);
    assert_eq!(error.message(), "Bluetooth adapter is powered off");
    f.remove_adapter()?;
    assert_eq!(
        f.backend.adapter_state()?,
        allblue_ble::BleAdapterState::Unsupported
    );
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
    lost: mpsc::Sender<DisconnectKind>,
}
impl InboundSink for Sink {
    fn push_data(&self, _: &[u8]) {}
    fn push_flow_control(&self, _: &[u8]) {}
    fn notify_write_ready(&self) {
        let _ = self.ready.send(());
    }
    fn notify_state_changed(&self, _: ConnectionState) {}
    fn disconnect(&self, reason: DisconnectReason) {
        let _ = self.lost.send(reason.kind);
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
    assert_eq!(
        lost_rx.recv_timeout(WAIT)?,
        DisconnectKind::BluetoothLinkLost
    );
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

#[test]
fn flow_and_data_share_signal_order() -> TestResult {
    use allblue_ble::{BleChannelDriver, BleEndpoint};
    use allblue_core::PacketKind;
    let f = Fixture::new(false)?;
    let flow = format!("{}/char0003", fixture::SERVICE);
    let data = format!("{}/char0001", fixture::SERVICE);
    f.add_characteristic(&flow, "ff03")?;
    f.add_characteristic(&data, "ff01")?;
    let ch = BleChannelDriver::open(&f.backend, BleEndpoint::new(ADDRESS))?;
    let packets = ch.watch_packets();
    for seq in 0..32u8 {
        for path in [&flow, &data] {
            f.property(
                path,
                "org.bluez.GattCharacteristic1",
                "Value",
                Value::from(vec![seq]),
            )?;
        }
    }
    let deadline = std::time::Instant::now() + WAIT;
    for seq in 0..32u8 {
        for (uuid, kind) in [
            (0xff03, PacketKind::FlowControl),
            (0xff01, PacketKind::Data),
        ] {
            let packet = loop {
                if let Some(p) = packets.try_next()? {
                    break p;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            };
            assert_eq!(packet.kind, kind);
            assert_eq!(
                packet.source.map(|s| s.characteristic_uuid),
                Some(Uuid::assigned(uuid).0)
            );
            assert_eq!(packet.data, [seq]);
        }
    }
    Ok(())
}

#[test]
fn classic_inquiry_ends_after_live_spp_sighting() -> TestResult {
    use allblue_classic::{discovery::discover_with_options, ClassicDiscoveryOptions};
    if std::env::var_os("ALLBLUE_TEST_CLASSIC_CHILD").is_some() {
        let backend = allblue_classic::backend::NativeBackend::default();
        let mut watcher = discover_with_options(
            &backend,
            None,
            ClassicDiscoveryOptions {
                include_cached: false,
            },
        )?;
        let found: Vec<_> = watcher.by_ref().collect();
        assert_eq!(found.len(), 1);
        assert!(
            matches!(&found[0].detail, allblue_core::DeviceDetail::Classic(d) if d.class_of_device.is_none() && d.spp_uuids == [allblue_classic::SPP_STANDARD_UUID.to_string()])
        );
        return Ok(());
    }
    let f = Fixture::new(false)?;
    f.state.classic.store(true, Ordering::Release);
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "classic_inquiry_ends_after_live_spp_sighting"])
        .env("ALLBLUE_TEST_CLASSIC_CHILD", "1")
        .env("DBUS_SYSTEM_BUS_ADDRESS", &f.address)
        .spawn()?;
    let deadline = std::time::Instant::now() + WAIT;
    while !f.state.scanning.load(Ordering::Acquire) {
        if std::time::Instant::now() >= deadline || child.try_wait()?.is_some() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Classic inquiry did not start".into());
        }
        std::thread::yield_now();
    }
    f.bus
        .object_server()
        .at("/org/bluez/hci0/dev_live", Device(f.state.clone()))?;
    f.property(
        fixture::ADAPTER,
        "org.bluez.Adapter1",
        "Discovering",
        Value::from(false),
    )?;
    loop {
        if let Some(status) = child.try_wait()? {
            assert!(status.success());
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err("Classic inquiry did not complete".into());
        }
        std::thread::yield_now();
    }
}

#[test]
fn targeted_prepared_writes_keep_the_queue_cutoff_and_selected_confirmation() -> TestResult {
    use allblue_ble::{BleChannelDriver, BleEndpoint, BleProfile, BleWriteRequest, CustomProfile};
    use allblue_core::{WriteConfirmation, WriteMode, WriteOutcome};
    use std::sync::atomic::AtomicUsize;

    let fixture = Fixture::new(false)?;
    let mut ep = BleEndpoint::new(ADDRESS);
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: SERVICE,
        write_uuid: CHAR,
        notify_uuid: Some(CHAR),
        flow_uuid: None,
        write_property: WritePropertyMode::WithoutResponse,
    });
    ep.channel.override_chunk_size = Some(2);
    ep.channel.inter_chunk_delay = Duration::from_secs(2);
    let channel = BleChannelDriver::open(&fixture.backend, ep)?;
    let command = BleWriteRequest {
        characteristic_uuid: Some(CHAR),
        with_response: Some(false),
        mode: WriteMode::Chunked,
    };
    let request = BleWriteRequest {
        with_response: Some(true),
        ..command
    };
    let stalled = channel.prepare_write();
    let active = channel.prepare_write();
    let operation = std::thread::spawn(move || {
        BleChannelDriver::write_prepared(
            active,
            b"abcd",
            command,
            Some(&|| panic!("unsent suffix")),
        )
    });
    let deadline = std::time::Instant::now() + WAIT;
    while fixture
        .state
        .writes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    channel.cancel_writes();
    let result = operation.join().map_err(|_| "active writer panicked")??;
    assert_eq!(result.outcome, WriteOutcome::Cancelled);
    assert_eq!((result.confirmed_bytes, result.unsubmitted_bytes), (2, 2));
    let stale = BleChannelDriver::write_prepared(stalled, b"X", request, None)?;
    assert_eq!(stale.outcome, WriteOutcome::Cancelled);
    assert_eq!((stale.confirmed_bytes, stale.unsubmitted_bytes), (0, 1));
    let submissions = AtomicUsize::new(0);
    for (target, observed, level) in [
        (request, false, WriteConfirmation::PeerAcknowledged),
        (command, true, WriteConfirmation::OsAccepted),
    ] {
        let fresh = BleChannelDriver::write_prepared(
            channel.prepare_write(),
            b"ok",
            target,
            Some(&|| {
                submissions.fetch_add(1, Ordering::SeqCst);
            }),
        )?;
        assert_eq!(fresh.outcome, WriteOutcome::Success);
        assert_eq!(
            (
                fresh.confirmed_bytes,
                fresh.confirmation,
                fresh.observes_submission
            ),
            (2, level, observed)
        );
    }
    assert_eq!(submissions.into_inner(), 1);
    let writes = fixture
        .state
        .writes
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        *writes,
        [
            ("command".into(), b"ab".to_vec()),
            ("request".into(), b"ok".to_vec()),
            ("command".into(), b"ok".to_vec())
        ]
    );
    Ok(())
}

#[test]
fn adapter_watch_reads_only_on_power_signals() -> TestResult {
    use allblue_ble::BleAdapterState::{Off, On};
    let f = Fixture::new(false)?;
    let watch = f.backend.watch_adapter_state()?;
    assert_eq!(watch.next(WAIT)?, On);
    f.state.powered.store(false, Ordering::Release);
    assert!(
        matches!(watch.next(Duration::from_millis(650)), Err(e) if e.code() == ErrorCode::Timeout)
    );
    f.property(
        "/org/bluez/hci0",
        "org.bluez.Adapter1",
        "Powered",
        Value::from(false),
    )?;
    assert_eq!(watch.next(WAIT)?, Off);
    watch.cancel();
    assert!(matches!(watch.next(WAIT), Err(e) if e.code() == ErrorCode::Cancelled));
    Ok(())
}
