use allblue_classic::{
    backend::mock::MockBackend, config::parse_address, devices, discover, ClassicChannelDriver,
    ClassicDetail, ClassicDevice, ClassicDeviceExt, ClassicEndpoint, DeviceFilter,
    SPP_STANDARD_UUID,
};
use allblue_core::{ConnectionState, Error, ErrorCode, Result, Transport, WriteMode};
use std::{
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

#[test]
fn addresses_accept_common_forms() -> Result<()> {
    for text in [
        "01:23:45:67:89:ab",
        "01-23-45-67-89-AB",
        "0123456789ab",
        "Bluetooth#BluetoothAA:BB:CC:DD:EE:FF-01:23:45:67:89:AB",
    ] {
        assert_eq!(parse_address(text)?, [1, 0x23, 0x45, 0x67, 0x89, 0xab]);
    }
    for text in [
        "",
        "01:23-45:67:89:AB",
        "AA:BB:CC:DD:EE:+F",
        "01234567890g",
        "0123456789a",
        "Bluetooth#Bluetooth01:23:45:67:89:AB-invalid",
    ] {
        assert!(matches!(parse_address(text), Err(e) if e.code() == ErrorCode::InvalidArg));
    }
    Ok(())
}

#[test]
fn loopback_delivers_independent_watch_and_pull_tracks() -> Result<()> {
    let backend = MockBackend::default();
    let mut endpoint = ClassicEndpoint::new("loop");
    let payload: Vec<u8> = (0..8 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    endpoint.channel.ring_capacity = payload.len();
    let ch = ClassicChannelDriver::open(&backend, endpoint)?;
    let mut watch = ch.watch();
    // Bound the watcher backlog while also crossing reader and writer chunk boundaries.
    for fragment in payload.chunks(63 * 1024 + 19) {
        ch.write(fragment, WriteMode::Default)?;
        let mut read = vec![0; fragment.len()];
        ch.read_exact(&mut read, Duration::from_secs(2))?;
        let mut seen = Vec::new();
        while seen.len() < fragment.len() {
            seen.extend(watch.next().ok_or_else(Error::disconnected)?);
        }
        assert_eq!(seen, fragment);
        assert_eq!(read, fragment);
    }
    assert_eq!(ch.dropped_inbound_bytes(), 0);
    ch.close()
}

#[test]
fn open_starts_reader_and_disconnect_ends_blocked_consumers() -> Result<()> {
    let backend = MockBackend::default();
    let ch = ClassicChannelDriver::open(&backend, ClassicEndpoint::new("loop"))?;
    ch.write(b"before watch", WriteMode::Default)?;
    ch.read_exact(&mut [0; 12], Duration::from_secs(1))?;
    let mut watch = ch.watch();
    let reader = ch.clone();
    let (ready, waiting) = mpsc::sync_channel(0);
    let (done, ended) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _ = ready.send(());
        let _ = done.send(reader.read_exact(&mut [0; 2], Duration::from_secs(1)));
    });
    assert!(waiting.recv().is_ok());
    let start = Instant::now();
    backend.disconnect()?;
    let result = ended
        .recv_timeout(Duration::from_millis(20))
        .map_err(|_| Error::timeout())?;
    assert!(start.elapsed() < Duration::from_millis(20));
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
    assert_eq!(watch.next(), None);
    assert_eq!(ch.state(), ConnectionState::Disconnected);
    assert!(worker.join().is_ok());
    ch.close()
}

fn device(id: &str) -> ClassicDevice {
    ClassicDevice {
        id: id.into(),
        name: None,
        detail: ClassicDetail {
            class_of_device: None,
            paired: true,
            rssi: Some(-45),
            spp_uuids: vec!["aabbccdd-0001-4000-8000-010203040506".into()],
            mfi_protocols: vec!["com.example.serial".into()],
        },
    }
}

#[test]
fn predicate_filters_both_snapshot_and_live_results() -> Result<()> {
    let backend = MockBackend::new(vec![device("include-1"), device("exclude")]);
    let filter: DeviceFilter = Arc::new(|d| d.id.starts_with("include"));
    let snapshot = devices(&backend, Some(filter.clone()))?;
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].transport, Transport::Classic);
    let endpoint = snapshot[0].to_endpoint()?;
    assert_eq!(endpoint.device_id, "include-1");
    assert_ne!(endpoint.spp_uuid, SPP_STANDARD_UUID);
    assert_eq!(
        endpoint.spp_uuid.to_string(),
        device("").detail.spp_uuids[0]
    );
    assert_eq!(endpoint.mfi_protocol.as_deref(), Some("com.example.serial"));
    let watcher = discover(&backend, Some(filter))?;
    assert_eq!(watcher.try_next()?, Some(snapshot[0].clone()));
    backend.advertise(device("exclude"));
    backend.advertise(device("include-2"));
    assert_eq!(watcher.try_next()?.map(|d| d.id), Some("include-2".into()));
    assert_eq!(watcher.try_next()?, None);
    watcher.close();
    backend.advertise(device("include-late"));
    Ok(())
}

#[test]
fn explicit_channel_range_and_sdp_defaults() -> allblue_core::Result<()> {
    let ep = allblue_classic::ClassicEndpoint::new("peer");
    assert_eq!(ep.direct_channel()?, None);
    for channel in 0..=u8::MAX {
        let result = ep.clone().with_rfcomm_channel(channel).direct_channel();
        match channel {
            0 => assert_eq!(result?, None),
            1..=30 => assert_eq!(result?, Some(channel)),
            _ => assert_eq!(
                result
                    .err()
                    .unwrap_or_else(|| panic!("Expected an error"))
                    .code(),
                allblue_core::ErrorCode::InvalidArg
            ),
        }
    }
    Ok(())
}
