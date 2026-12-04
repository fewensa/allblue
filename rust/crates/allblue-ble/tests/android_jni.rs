use allblue_ble::{
    Advertisement, BleDetail, Characteristic, DiscoveredService, NotificationHandler, ScanSink,
    Uuid,
};
use allblue_core::{
    ConnectionState, DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink,
};
use std::{
    sync::{atomic::Ordering, mpsc, Arc},
    time::{Duration, Instant},
};

#[path = "../src/backend/android_jni/state.rs"]
mod state;

use state::{
    build_advertisement, decode_connected_devices, decode_error_code, decode_services, lock,
    normalize_android_address, parse_bridge_error, scan_registry, session_registry,
    BleSessionState, HandleRegistry, ScanState,
};

struct RecordingSink {
    ready: mpsc::Sender<()>,
    reasons: mpsc::Sender<DisconnectReason>,
}

impl InboundSink for RecordingSink {
    fn push_data(&self, _: &[u8]) {}
    fn push_flow_control(&self, _: &[u8]) {}
    fn notify_write_ready(&self) {
        let _ = self.ready.send(());
    }
    fn notify_state_changed(&self, _: ConnectionState) {}
    fn disconnect(&self, reason: DisconnectReason) {
        let _ = self.reasons.send(reason);
    }
    fn report_error(&self, _: Error) {}
}

struct RecordingScan {
    ads: mpsc::Sender<Advertisement>,
    errors: mpsc::Sender<Error>,
}

impl ScanSink for RecordingScan {
    fn advertisement(&self, ad: Advertisement) {
        let _ = self.ads.send(ad);
    }
    fn report_error(&self, error: Error) {
        let _ = self.errors.send(error);
    }
}

#[test]
fn handle_registry_drops_late_callbacks_safely(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let registry = HandleRegistry::<BleSessionState>::new();
    let session = BleSessionState::new()?;
    let handle = registry.insert(&session);
    assert!(registry.get(handle).is_some());

    drop(session);
    assert!(registry.get(handle).is_none());

    let session2 = BleSessionState::new()?;
    let handle2 = registry.insert(&session2);
    assert_ne!(handle, handle2);
    registry.remove(handle2);
    assert!(registry.get(handle2).is_none());

    // Global registries are initialized and safe to probe with unknown handles.
    assert!(scan_registry().get(u64::MAX).is_none());
    assert!(session_registry().get(u64::MAX).is_none());
    Ok(())
}

#[test]
fn bridge_error_and_connected_devices_decoding(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    assert_eq!(decode_error_code(-1), ErrorCode::InvalidArg);
    assert_eq!(decode_error_code(-2), ErrorCode::NotFound);
    assert_eq!(decode_error_code(-3), ErrorCode::Permission);
    assert_eq!(decode_error_code(-4), ErrorCode::Timeout);
    assert_eq!(decode_error_code(-5), ErrorCode::Disconnected);
    assert_eq!(decode_error_code(-6), ErrorCode::PacketTooBig);
    assert_eq!(decode_error_code(-7), ErrorCode::Unsupported);
    assert_eq!(decode_error_code(-8), ErrorCode::Busy);
    assert_eq!(decode_error_code(-9), ErrorCode::Io);
    assert_eq!(decode_error_code(-10), ErrorCode::Internal);

    let perm = parse_bridge_error("-3:Missing BLUETOOTH_CONNECT");
    assert_eq!(perm.code(), ErrorCode::Permission);
    assert!(perm.message().contains("BLUETOOTH_CONNECT"));

    let entries = vec![
        String::new(),
        "AA:BB:CC:DD:EE:FF".into(),
        "ThermalPrinter".into(),
        "11:22:33:44:55:66".into(),
        String::new(),
    ];
    let devices = decode_connected_devices(&entries)?;
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].id, "AA:BB:CC:DD:EE:FF");
    assert_eq!(devices[0].name.as_deref(), Some("ThermalPrinter"));
    assert_eq!(devices[1].id, "11:22:33:44:55:66");
    assert_eq!(devices[1].name, None);

    let err = decode_connected_devices(&["-7:BLE unavailable".into()]);
    assert!(matches!(err, Err(e) if e.code() == ErrorCode::Unsupported));

    assert_eq!(
        normalize_android_address("aa-bb-cc-dd-ee-ff"),
        "AA:BB:CC:DD:EE:FF"
    );
    assert_eq!(
        normalize_android_address("aa:bb:cc:dd:ee:ff"),
        "AA:BB:CC:DD:EE:FF"
    );
    Ok(())
}

#[test]
fn session_state_handles_connect_subscribe_write_ready_and_notifications(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let session = BleSessionState::new()?;
    let (ready_tx, ready_rx) = mpsc::channel();
    let (state_tx, state_rx) = mpsc::channel();
    lock(&session.pending).sink = Some(Arc::new(RecordingSink {
        ready: ready_tx,
        reasons: state_tx,
    }));

    let svc_uuid = Uuid::assigned(0xff00);
    let notify_uuid = Uuid::assigned(0xff01);
    let write_uuid = Uuid::assigned(0xff02);
    let flow_uuid = Uuid::assigned(0xff03);

    let services = decode_services(
        &[svc_uuid.to_string()],
        &[3],
        &[
            notify_uuid.to_string(),
            write_uuid.to_string(),
            flow_uuid.to_string(),
        ],
        &[0x10, 0x04, 0x10],
    );
    assert_eq!(services.len(), 1);
    assert_eq!(services[0].characteristics.len(), 3);

    session.on_connected(247, services);
    assert_eq!(session.observed_mtu.load(Ordering::Acquire), 0);
    assert_eq!(session.mtu.load(Ordering::Acquire), 247);
    let discovered = session.wait(None, |p| p.connected.take())?;
    assert_eq!(discovered[0].uuid, svc_uuid);

    session.on_mtu_changed(512);
    assert_eq!(session.observed_mtu.load(Ordering::Acquire), 512);
    assert_eq!(session.mtu.load(Ordering::Acquire), 512);

    // Arm handler before subscription completes, then verify early notification delivery.
    let (notif_tx, notif_rx) = mpsc::channel();
    lock(&session.pending).handlers.insert(
        (svc_uuid, flow_uuid),
        Arc::new(move |bytes| {
            let _ = notif_tx.send(bytes.to_vec());
        }),
    );
    session.on_notification(svc_uuid, flow_uuid, vec![0x01, 0x04]);
    session.on_subscribe_complete(0);
    session.wait(None, |p| p.subscription.take())?;
    assert_eq!(notif_rx.recv_timeout(Duration::from_secs(2))?, [0x01, 0x04]);

    // Write completion and write-ready notification.
    session.ready.store(false, Ordering::Release);
    session.on_write_complete(0);
    session.wait(None, |p| p.write.take())?;
    session.on_write_ready();
    assert!(session.ready.load(Ordering::Acquire));
    ready_rx.recv_timeout(Duration::from_secs(2))?;

    // RSSI read completion.
    session.on_rssi_read(-58, 0);
    assert_eq!(session.wait(None, |p| p.rssi.take())?, -58);

    // Disconnect notifies sink cleanly.
    session.on_disconnected(19);
    let reason = state_rx.recv_timeout(Duration::from_secs(2))?;
    assert_eq!(reason.kind, DisconnectKind::BluetoothLinkLost);
    assert_eq!(reason.error.and_then(|e| e.os_error()), Some(19));
    Ok(())
}

#[test]
fn first_link_or_local_close_wins() -> Result<(), Box<dyn std::error::Error>> {
    for local in [false, true] {
        let session = BleSessionState::new()?;
        let (ready, _) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        lock(&session.pending).sink = Some(Arc::new(RecordingSink { ready, reasons: tx }));
        let close = || {
            session.close(
                state::disconnected(),
                DisconnectReason::new(DisconnectKind::LocalClose),
            )
        };
        if local {
            close();
        }
        session.on_disconnected(0);
        session.on_disconnected(133);
        close();
        let reason = rx.recv_timeout(Duration::from_secs(2))?;
        assert_eq!(
            reason.kind,
            if local {
                DisconnectKind::LocalClose
            } else {
                DisconnectKind::BluetoothLinkLost
            }
        );
        assert!(reason.error.is_none());
        assert!(rx.try_recv().is_err());
    }
    Ok(())
}

#[test]
fn disconnect_and_connect_failure_wake_blocked_waiters(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let session = BleSessionState::new()?;
    let (started_tx, started_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let cloned = session.clone();
    std::thread::spawn(move || {
        let res = cloned.wait(None, |p| {
            let _ = started_tx.send(());
            p.write.take()
        });
        let _ = done_tx.send(res);
    });
    started_rx.recv_timeout(Duration::from_secs(2))?;
    session.on_disconnected(8);
    assert!(matches!(
        done_rx.recv_timeout(Duration::from_secs(2))?,
        Err(e) if e.code() == ErrorCode::Disconnected
    ));

    let failed = BleSessionState::new()?;
    failed.on_connect_failed(-3, "Permission denied".into());
    assert!(matches!(
        failed.wait(Some(Instant::now() + Duration::from_secs(1)), |p| p.connected.take()),
        Err(e) if e.code() == ErrorCode::Permission
    ));
    Ok(())
}

#[test]
fn scan_state_delivers_advertisements_and_reports_failures(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let (ads_tx, ads_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();
    let scan = ScanState::new(Arc::new(RecordingScan {
        ads: ads_tx,
        errors: err_tx,
    }))?;

    let ad = build_advertisement(
        "AA:BB:CC:DD:EE:FF".into(),
        "Labeler".into(),
        -49,
        true,
        vec!["FF00".into()],
        vec![(0x1234, vec![0xaa, 0xbb])],
    );
    scan.on_result(ad);
    let received = ads_rx.recv_timeout(Duration::from_secs(2))?;
    assert_eq!(received.id, "AA:BB:CC:DD:EE:FF");
    assert_eq!(received.name.as_deref(), Some("Labeler"));
    assert_eq!(
        received.detail.service_uuids,
        [Uuid::assigned(0xff00).to_string()]
    );
    assert_eq!(
        received.detail.manufacturer_data,
        [(0x1234, vec![0xaa, 0xbb])]
    );

    scan.on_failed(2);
    let err = err_rx.recv_timeout(Duration::from_secs(2))?;
    assert_eq!(err.code(), ErrorCode::Io);
    assert_eq!(err.os_error(), Some(2));

    scan.stop();
    Ok(())
}
