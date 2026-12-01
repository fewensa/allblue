use allblue_classic::{config, discovery, ClassicDetail, ClassicDevice, Uuid, SPP_STANDARD_UUID};
use allblue_core::{Error, ErrorCode};
use std::{
    sync::{mpsc, Arc},
    time::Duration,
};

#[path = "../src/backend/android_jni/state.rs"]
mod state;

use state::{
    build_found_device, canonical_android_address, decode_bonded_devices, decode_error_code,
    filter_spp_uuids, parse_bridge_error, scan_registry, session_registry, ClassicScanState,
    ClassicStreamState, HandleRegistry,
};

struct RecordingScan(mpsc::Sender<ClassicDevice>);

impl discovery::ScanSink for RecordingScan {
    fn found(&self, device: ClassicDevice) {
        let _ = self.0.send(device);
    }
    fn report_error(&self, _: Error) {}
}

#[test]
fn handle_registry_drops_late_callbacks_safely() {
    let registry = HandleRegistry::<ClassicStreamState>::new();
    let stream = ClassicStreamState::new();
    let handle = registry.insert(&stream);
    assert!(registry.get(handle).is_some());

    drop(stream);
    assert!(registry.get(handle).is_none());

    let stream2 = ClassicStreamState::new();
    let handle2 = registry.insert(&stream2);
    assert_ne!(handle, handle2);
    registry.remove(handle2);
    assert!(registry.get(handle2).is_none());

    assert!(scan_registry().get(u64::MAX).is_none());
    assert!(session_registry().get(u64::MAX).is_none());
}

#[test]
fn bonded_devices_and_spp_uuid_filtering() -> std::result::Result<(), Box<dyn std::error::Error>> {
    assert_eq!(decode_error_code(-3), ErrorCode::Permission);
    assert_eq!(decode_error_code(-4), ErrorCode::Timeout);
    assert_eq!(decode_error_code(-7), ErrorCode::Unsupported);
    assert_eq!(decode_error_code(-9), ErrorCode::Io);

    let err = parse_bridge_error("-4:RFCOMM connect timed out");
    assert_eq!(err.code(), ErrorCode::Timeout);

    let vendor_uuid = "12345678-1234-1234-1234-1234567890ab";
    let a2dp_uuid = "0000110a-0000-1000-8000-00805f9b34fb";
    let filtered = filter_spp_uuids(vec![
        a2dp_uuid.into(),
        vendor_uuid.into(),
        SPP_STANDARD_UUID.to_string(),
    ]);
    assert_eq!(
        filtered,
        [SPP_STANDARD_UUID.to_string(), vendor_uuid.into()]
    );

    let entries = vec![
        String::new(),
        "11:22:33:44:55:66".into(),
        "ReceiptPrinter".into(),
        format!("{a2dp_uuid},{}", SPP_STANDARD_UUID),
    ];
    let devices = decode_bonded_devices(&entries)?;
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, "11:22:33:44:55:66");
    assert_eq!(devices[0].name.as_deref(), Some("ReceiptPrinter"));
    assert!(devices[0].detail.paired);
    assert_eq!(devices[0].detail.spp_uuids, [SPP_STANDARD_UUID.to_string()]);

    let denied = decode_bonded_devices(&["-3:Missing permission".into()]);
    assert!(matches!(denied, Err(e) if e.code() == ErrorCode::Permission));
    Ok(())
}

#[test]
fn canonical_android_address_validates_and_normalizes(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        canonical_android_address("aa-bb-cc-dd-ee-ff")?,
        "AA:BB:CC:DD:EE:FF"
    );
    assert_eq!(
        canonical_android_address("aAbBcCdDeEfF")?,
        "AA:BB:CC:DD:EE:FF"
    );
    assert!(matches!(
        canonical_android_address("invalid-mac"),
        Err(e) if e.code() == ErrorCode::InvalidArg
    ));
    Ok(())
}

#[test]
fn stream_state_orders_chunks_and_wakes_on_eof_or_error(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let stream = ClassicStreamState::new();
    let producer = stream.clone();
    std::thread::spawn(move || {
        producer.push_data(b"hello ");
        producer.push_data(b"world");
        producer.on_disconnected(0, String::new());
    });

    let mut collected = Vec::new();
    let mut buf = [0u8; 4];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        collected.extend_from_slice(&buf[..n]);
    }
    assert_eq!(collected, b"hello world");
    assert!(stream.is_closed());

    // Error disconnect wakes a blocked reader with ErrorCode::Io.
    let err_stream = ClassicStreamState::new();
    let reader_stream = err_stream.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = [0u8; 16];
        let _ = done_tx.send(reader_stream.read(&mut out));
    });
    err_stream.on_disconnected(-9, "Peer reset RFCOMM link".into());
    assert!(matches!(
        done_rx.recv_timeout(Duration::from_secs(2))?,
        Err(e) if e.code() == ErrorCode::Io
    ));

    // Local close wakes blocked reader cleanly with Ok(0).
    let local_stream = ClassicStreamState::new();
    let local_reader = local_stream.clone();
    let (local_tx, local_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = [0u8; 16];
        let _ = local_tx.send(local_reader.read(&mut out));
    });
    local_stream.close_local();
    assert_eq!(local_rx.recv_timeout(Duration::from_secs(2))??, 0);
    Ok(())
}

#[test]
fn scan_state_delivers_found_devices_with_rssi_and_stops(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = mpsc::channel();
    let scan = ClassicScanState::new(Arc::new(RecordingScan(tx)))?;
    let device = build_found_device(
        "AA:BB:CC:DD:EE:FF".into(),
        "MobileSPP".into(),
        true,
        Some(-61),
        vec![SPP_STANDARD_UUID.to_string()],
    );
    scan.on_found(device);
    let found = rx.recv_timeout(Duration::from_secs(2))?;
    assert_eq!(found.id, "AA:BB:CC:DD:EE:FF");
    assert_eq!(found.name.as_deref(), Some("MobileSPP"));
    assert_eq!(found.detail.rssi, Some(-61));
    assert!(found.detail.paired);
    assert_eq!(found.detail.spp_uuids, [SPP_STANDARD_UUID.to_string()]);

    scan.stop();
    Ok(())
}
