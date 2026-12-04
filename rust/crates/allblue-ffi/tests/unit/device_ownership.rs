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
            address: None,
            manufacturer_data: vec![(42, vec![1, 2, 3]), (19, vec![]), (42, vec![0, 255])],
            local_name: Some("advertised".into()),
            tx_power_level: Some(0),
            service_data: vec![("ff00".into(), vec![0, 7])],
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
        use crate::device::metadata::{
            allblue_device_ble_metadata, allblue_device_ble_service_data,
        };
        let mut meta = std::mem::MaybeUninit::uninit();
        assert_eq!(allblue_device_ble_metadata(first, meta.as_mut_ptr()), 0);
        let meta = meta.assume_init();
        assert_eq!(CStr::from_ptr(meta.local_name).to_bytes(), b"advertised");
        assert_eq!(
            (
                meta.has_tx_power_level,
                meta.tx_power_level,
                meta.service_data_count
            ),
            (1, 0, 1)
        );
        let mut service = std::mem::MaybeUninit::uninit();
        assert_eq!(
            allblue_device_ble_service_data(first, 0, service.as_mut_ptr()),
            0
        );
        let service = service.assume_init();
        assert_eq!(
            std::slice::from_raw_parts(service.uuid.cast::<u8>(), service.uuid_len),
            b"ff00"
        );
        assert_eq!(
            std::slice::from_raw_parts(service.data, service.data_len),
            [0, 7]
        );
        use crate::device::metadata::{
            allblue_device_ble_advertisement, allblue_device_ble_manufacturer_record,
        };
        let mut ad = std::mem::MaybeUninit::uninit();
        assert_eq!(allblue_device_ble_advertisement(first, ad.as_mut_ptr()), 0);
        let ad = ad.assume_init();
        assert!(ad.address.is_null());
        assert_eq!(ad.manufacturer_record_count, 3);
        let mut record = std::mem::MaybeUninit::uninit();
        for (index, (id, expected)) in [(42, &[1, 2, 3][..]), (19, &[]), (42, &[0, 255])]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                allblue_device_ble_manufacturer_record(first, index, record.as_mut_ptr()),
                0
            );
            let record = record.assume_init_ref();
            assert_eq!(record.company_id, id);
            assert_eq!(
                std::slice::from_raw_parts(record.data, record.data_len),
                expected
            );
        }
        assert_ne!(
            allblue_device_ble_manufacturer_record(first, 3, record.as_mut_ptr()),
            0
        );
        let port = &*array.add(1);
        assert_eq!((port.vid, port.pid), (12, 34));
        assert_eq!(CStr::from_ptr(port.path).to_bytes(), b"/dev/port");
        assert_eq!(CStr::from_ptr(port.serial_number).to_bytes(), b"serial");
        allblue_devices_free(array, 2);
    }
    Ok(())
}

#[test]
fn android_usb_descriptors_borrow_the_device_record() -> allblue_core::Result<()> {
    use crate::abi::*;
    use crate::device::metadata::allblue_device_usb_interfaces;
    use allblue_core::{ALLBlueDevice, DeviceDetail, Transport, UsbDetail, UsbInterfaceDescriptor};
    let d = ALLBlueDevice {
        id: "attachment".into(),
        name: None,
        transport: Transport::Usb,
        detail: DeviceDetail::Usb(UsbDetail {
            vid: 1,
            pid: 2,
            device_name: Some("/dev/bus/usb/001/004".into()),
            interfaces: vec![UsbInterfaceDescriptor {
                number: 7,
                alternate_setting: 1,
                class_code: 255,
                subclass_code: 4,
                protocol_code: 2,
                endpoint_count: 3,
            }],
            ..Default::default()
        }),
    };
    let row = allblue_device_t::from_core(d)?;
    let mut items = std::ptr::null();
    let mut count = 0;
    // SAFETY: row is an unmodified live discovery record and both outputs are writable.
    let status = unsafe { allblue_device_usb_interfaces(&row, &mut items, &mut count) };
    assert_eq!(status, 0);
    assert_eq!(count, 1);
    // SAFETY: the successful call returned count nonempty interface descriptors owned by row.
    let f = unsafe { &*items };
    assert_eq!(
        (
            f.number,
            f.alternate_setting,
            f.class_code,
            f.subclass_code,
            f.protocol_code,
            f.endpoint_count
        ),
        (7, 1, 255, 4, 2, 3)
    );
    Ok(())
}
