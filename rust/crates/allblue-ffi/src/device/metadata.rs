use super::string;
use crate::{
    abi::*,
    boundary::{handle, invalid, output, status},
};
use allblue_core::{Result, Transport};
use std::ffi::{c_char, CString};
use std::ptr;

pub(super) struct Metadata {
    name: Option<CString>,
    power: Option<i16>,
    services: Vec<(String, Vec<u8>)>,
}

impl Metadata {
    pub(super) fn new(
        name: Option<String>,
        power: Option<i16>,
        services: Vec<(String, Vec<u8>)>,
    ) -> Result<Option<Box<Self>>> {
        if name.is_none() && power.is_none() && services.is_empty() {
            return Ok(None);
        }
        Ok(Some(Box::new(Self {
            name: name.map(string).transpose()?,
            power,
            services,
        })))
    }
}

unsafe fn metadata<'a>(device: *const allblue_device_t) -> Result<Option<&'a Metadata>> {
    // SAFETY: caller borrows an unmodified library-owned discovery record.
    unsafe {
        let d = handle(device)?;
        if d.transport != Transport::Ble as i32 {
            return Err(invalid("Expected BLE device"));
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
            let m = metadata(device)?;
            let power = m.and_then(|m| m.power);
            output(
                out,
                allblue_ble_metadata_t {
                    local_name: m
                        .and_then(|m| m.name.as_ref())
                        .map_or(ptr::null(), |s| s.as_ptr()),
                    has_tx_power_level: power.is_some().into(),
                    tx_power_level: power.unwrap_or_default(),
                    service_data_count: m.map_or(0, |m| m.services.len()),
                },
            )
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
            let (id, bytes) = metadata(device)?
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
