use allblue_ble::backend::mock::{MockBleBackend, MockPeripheral};
use allblue_ble::*;
use allblue_core::{DeviceDetail, Transport};
use std::sync::Arc;

#[test]
fn mac_extraction_respects_offsets_order_and_caller_rules() {
    let bytes = [0, 1, 2, 3, 4, 5, 6];
    let standard = MacExtractor::StandardBigEndian { offset: 1 };
    let reversed = MacExtractor::ReversedLittleEndian { offset: 1 };
    assert_eq!(
        standard.extract(None, 0, &bytes),
        Some(MacAddress([1, 2, 3, 4, 5, 6]))
    );
    let rules = MacExtractor::PrefixFiltered {
        rules: vec![("rev".into(), Box::new(reversed))],
        fallback: Some(Box::new(standard)),
    };
    assert_eq!(
        rules.extract(Some("rev-one"), 0, &bytes),
        Some(MacAddress([6, 5, 4, 3, 2, 1]))
    );
    assert_eq!(
        rules.extract(None, 0, &bytes),
        Some(MacAddress([1, 2, 3, 4, 5, 6]))
    );
    assert!(MacExtractor::ReversedLittleEndian { offset: usize::MAX }
        .extract(None, 0, &bytes)
        .is_none());
    assert!(MacExtractor::default()
        .extract(None, 0, &bytes[..5])
        .is_none());
    let custom = MacExtractor::Custom(Arc::new(|name, id, bytes| {
        (name == Some("sample") && id == 10)
            .then(|| bytes.get(1..7)?.try_into().ok())
            .flatten()
    }));
    assert_eq!(
        custom
            .extract(Some("sample"), 10, &bytes)
            .map(|mac| mac.to_string())
            .as_deref(),
        Some("01:02:03:04:05:06")
    );
    assert!(custom.extract(None, 10, &bytes).is_none());
}

#[test]
fn discovery_filters_complete_ble_details_and_stops_each_scan_on_drop() -> allblue_core::Result<()>
{
    let device = Advertisement {
        id: "device".into(),
        name: None,
        detail: BleDetail {
            rssi: -60,
            connectable: true,
            service_uuids: vec!["ff00".into()],
            manufacturer_data: vec![(12, vec![1, 2, 3])],
            ..Default::default()
        },
    };
    let backend = MockBleBackend::new(MockPeripheral::new(device.clone(), vec![]));
    let filter: DeviceFilter =
        Arc::new(|d| matches!(&d.detail,DeviceDetail::Ble(b) if b.rssi >= -50));
    assert!(devices(&backend, Some(filter.clone()))?.is_empty());
    assert_eq!(devices(&backend, None)?, vec![device.clone().into()]);
    let watcher = discover(&backend, Some(filter))?;
    let other = discover(&backend, None)?;
    backend.advertise(device.clone());
    assert!(watcher.try_next()?.is_none());
    drop(other);
    assert_eq!(backend.active_scans(), 1);
    let mut updated = device;
    updated.detail.rssi = -40;
    backend.advertise(updated.clone());
    let seen = watcher
        .try_next()?
        .unwrap_or_else(|| panic!("Missing advertisement"));
    assert_eq!(seen.transport, Transport::Ble);
    assert_eq!(seen.to_endpoint()?.device_id, updated.id);
    assert_eq!(seen, updated.into());
    drop(watcher);
    assert_eq!(backend.active_scans(), 0);
    Ok(())
}
