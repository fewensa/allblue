use crate::abi::allblue_device_t;
use crate::device::{allblue_devices_free, devices};
use allblue_core::{ALLBlueDevice, BleDetail, DeviceDetail, Result, SerialDetail, Transport};
use std::ffi::CStr;

#[test]
fn device_array_owns_advertising_and_serial_fields() -> Result<()> {
    let ble = ALLBlueDevice {
        id: "ble-id".into(),
        name: None,
        transport: Transport::Ble,
        detail: DeviceDetail::Ble(BleDetail {
            rssi: -55,
            connectable: true,
            service_uuids: vec!["service".into()],
            manufacturer_data: vec![(42, vec![1, 2, 3])],
        }),
    };
    let serial = ALLBlueDevice {
        id: "serial-id".into(),
        name: Some("port".into()),
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(SerialDetail {
            path: "/dev/port".into(),
            vid: Some(12),
            pid: Some(34),
            serial_number: Some("serial".into()),
        }),
    };
    let array = devices(vec![
        allblue_device_t::from_core(ble)?,
        allblue_device_t::from_core(serial)?,
    ]);
    // SAFETY: this test owns both array elements and borrows their fields until the single free.
    unsafe {
        let first = &*array;
        assert!(first.name.is_null());
        assert_eq!(first.rssi, -55);
        assert_eq!(first.manufacturer_company_id, 42);
        assert_eq!(
            std::slice::from_raw_parts(first.manufacturer_data, first.manufacturer_data_len),
            [1, 2, 3]
        );
        assert_eq!(first.service_uuids_len, 1);
        assert_eq!(CStr::from_ptr(*first.service_uuids).to_bytes(), b"service");
        let port = &*array.add(1);
        assert_eq!((port.vid, port.pid), (12, 34));
        assert_eq!(CStr::from_ptr(port.path).to_bytes(), b"/dev/port");
        assert_eq!(CStr::from_ptr(port.serial_number).to_bytes(), b"serial");
        allblue_devices_free(array, 2);
    }
    Ok(())
}
