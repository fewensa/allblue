use super::{display_string, string};
use crate::{
    abi::*,
    boundary::{handle, invalid, output, status},
};
use allblue_core::{Result, Transport};
use std::ffi::{c_char, CString};
use std::ptr;

#[derive(Default)]
pub(super) struct Metadata {
    interfaces: Vec<allblue_usb_interface_t>,
    name: Option<CString>,
    address: Option<CString>,
    records: Vec<(u16, Vec<u8>)>,
    power: Option<i16>,
    services: Vec<(String, Vec<u8>)>,
}

impl Metadata {
    pub(super) fn usb(interfaces: Vec<allblue_core::UsbInterfaceDescriptor>) -> Option<Box<Self>> {
        (!interfaces.is_empty()).then(|| {
            Box::new(Self {
                interfaces: interfaces
                    .into_iter()
                    .map(|d| allblue_usb_interface_t {
                        number: d.number,
                        alternate_setting: d.alternate_setting,
                        class_code: d.class_code,
                        subclass_code: d.subclass_code,
                        protocol_code: d.protocol_code,
                        endpoint_count: d.endpoint_count,
                    })
                    .collect(),
                ..Default::default()
            })
        })
    }

    pub(super) fn new(
        name: Option<String>,
        address: Option<String>,
        records: Vec<(u16, Vec<u8>)>,
        power: Option<i16>,
        services: Vec<(String, Vec<u8>)>,
    ) -> Result<Option<Box<Self>>> {
        let name = display_string(name);
        if services.iter().any(|(uuid, _)| uuid.contains('\0')) {
            return Err(invalid("NUL in service data UUID"));
        }
        if name.is_none()
            && power.is_none()
            && services.is_empty()
            && address.is_none()
            && records.is_empty()
        {
            return Ok(None);
        }
        Ok(Some(Box::new(Self {
            address: address.map(string).transpose()?,
            records,
            name,
            power,
            services,
            ..Default::default()
        })))
    }
}

unsafe fn metadata<'a>(
    device: *const allblue_device_t,
    transport: Transport,
) -> Result<Option<&'a Metadata>> {
    // SAFETY: caller borrows an unmodified library-owned discovery record.
    unsafe {
        let d = handle(device)?;
        if d.transport != transport as i32 {
            return Err(invalid("Unexpected device transport"));
        }
        if d.service_uuids.is_null() {
            return Ok(None);
        }
        Ok((*d.service_uuids.sub(1)).cast::<Metadata>().as_ref())
    }
}

/// Query an unmodified discovery record. All returned pointers borrow the device.
#[no_mangle]
pub unsafe extern "C" fn allblue_device_ble_metadata(
    device: *const allblue_device_t,
    out: *mut allblue_ble_metadata_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: device remains live and the output is distinct writable storage.
        unsafe {
            let m = metadata(device, Transport::Ble)?;
            output(out, fields(m))
        }
    })
}

/// Read one service-data record. UUID is UTF-8 of uuid_len bytes. All pointers borrow device.
#[no_mangle]
pub unsafe extern "C" fn allblue_device_ble_service_data(
    device: *const allblue_device_t,
    index: usize,
    out: *mut allblue_ble_service_data_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: device remains live and the output is distinct writable storage.
        unsafe {
            let (id, bytes) = metadata(device, Transport::Ble)?
                .and_then(|m| m.services.get(index))
                .ok_or_else(|| invalid("Service data index"))?;
            output(
                out,
                allblue_ble_service_data_t {
                    uuid: id.as_ptr().cast::<c_char>(),
                    uuid_len: id.len(),
                    data: bytes.as_ptr(),
                    data_len: bytes.len(),
                },
            )
        }
    })
}

fn fields(m: Option<&Metadata>) -> allblue_ble_metadata_t {
    let power = m.and_then(|m| m.power);
    allblue_ble_metadata_t {
        local_name: m
            .and_then(|m| m.name.as_ref())
            .map_or(ptr::null(), |s| s.as_ptr()),
        has_tx_power_level: power.is_some().into(),
        tx_power_level: power.unwrap_or_default(),
        service_data_count: m.map_or(0, |m| m.services.len()),
    }
}

/// Query a library-owned BLE device. Returned fields borrow its discovery record.
#[no_mangle]
pub unsafe extern "C" fn allblue_device_ble_advertisement(
    device: *const allblue_device_t,
    out: *mut allblue_ble_advertisement_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides a live library record and distinct writable output.
        unsafe {
            let m = metadata(device, Transport::Ble)?;
            output(
                out,
                allblue_ble_advertisement_t {
                    metadata: fields(m),
                    address: m
                        .and_then(|m| m.address.as_ref())
                        .map_or(ptr::null(), |s| s.as_ptr()),
                    manufacturer_record_count: m.map_or(0, |m| m.records.len()),
                },
            )
        }
    })
}

/// Borrow one manufacturer frame in advertisement order, including repeated company IDs.
#[no_mangle]
pub unsafe extern "C" fn allblue_device_ble_manufacturer_record(
    device: *const allblue_device_t,
    index: usize,
    out: *mut allblue_ble_manufacturer_record_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides a live library record and distinct writable output.
        unsafe {
            let (company_id, data) = metadata(device, Transport::Ble)?
                .and_then(|m| m.records.get(index))
                .ok_or_else(|| invalid("Manufacturer record index"))?;
            output(
                out,
                allblue_ble_manufacturer_record_t {
                    company_id: *company_id,
                    data: data.as_ptr(),
                    data_len: data.len(),
                },
            )
        }
    })
}

/// Borrow USB interface descriptors for the lifetime of an unmodified discovery record.
/// The record's path field carries the optional Android device name.
#[no_mangle]
pub unsafe extern "C" fn allblue_device_usb_interfaces(
    device: *const allblue_device_t,
    descriptors: *mut *const allblue_usb_interface_t,
    count: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides a borrowed discovery record and distinct writable outputs.
        unsafe {
            let items = metadata(device, Transport::Usb)?
                .map(|m| m.interfaces.as_slice())
                .unwrap_or_default();
            output(
                descriptors,
                if items.is_empty() {
                    ptr::null()
                } else {
                    items.as_ptr()
                },
            )?;
            output(count, items.len())
        }
    })
}
