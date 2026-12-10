use crate::abi::allblue_device_t;
use crate::boundary::invalid;
use allblue_core::{sanitize_device_text, ALLBlueDevice, DeviceDetail, Result};
use std::ffi::{c_char, CString};
use std::ptr;

pub(crate) mod metadata;
use metadata::Metadata;

fn string(s: String) -> Result<CString> {
    CString::new(s).map_err(|_| invalid("NUL in device string"))
}
fn display_string(s: Option<String>) -> Option<CString> {
    s.and_then(sanitize_device_text)
        .and_then(|text| CString::new(text).ok())
}

fn into_raw(s: Option<CString>) -> *const c_char {
    s.map_or(ptr::null(), |s| s.into_raw())
}

fn owned_slice<T>(items: Vec<T>) -> *const T {
    if items.is_empty() {
        ptr::null()
    } else {
        Box::into_raw(items.into_boxed_slice()).cast()
    }
}
unsafe fn take_slice<T>(p: *const T, n: usize) -> Box<[T]> {
    // SAFETY: p and n identify the same nonempty boxed slice created by owned_slice.
    unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(p.cast_mut(), n)) }
}
unsafe fn free_string(p: *const c_char) {
    if !p.is_null() {
        // SAFETY: this field owns one unmodified CString::into_raw allocation.
        drop(unsafe { CString::from_raw(p.cast_mut()) });
    }
}

impl allblue_device_t {
    pub(crate) fn from_core(d: ALLBlueDevice) -> Result<Self> {
        let id = string(d.id)?;
        let name = display_string(d.name);
        let mut serial = None;
        let mut path = None;
        let mut manufacturer_data = None;
        let mut item = Self {
            struct_size: size_of::<Self>() as u32,
            id: ptr::null(),
            name: ptr::null(),
            transport: d.transport as i32,
            rssi: 0,
            connectable: 0,
            paired: 0,
            vid: 0,
            pid: 0,
            interface_number: -1,
            serial_number: ptr::null(),
            path: ptr::null(),
            manufacturer_data: ptr::null(),
            manufacturer_data_len: 0,
            manufacturer_company_id: 0,
            service_uuids: ptr::null(),
            service_uuids_len: 0,
        };
        let mut metadata = None;
        let uuids = match d.detail {
            DeviceDetail::Ble(b) => {
                item.rssi = b.rssi;
                item.connectable = b.connectable.into();
                // ABI v1 carries one manufacturer record in advertisement order.
                if let Some((id, data)) = b.manufacturer_data.first() {
                    item.manufacturer_company_id = *id;
                    manufacturer_data = Some(data.clone());
                }
                metadata = Metadata::new(
                    b.local_name,
                    b.address,
                    b.manufacturer_data,
                    b.tx_power_level,
                    b.service_data,
                )?;
                b.service_uuids
            }
            DeviceDetail::Classic(c) => {
                item.rssi = c.rssi.unwrap_or_default();
                item.paired = c.paired.into();
                c.spp_uuids.into_iter().chain(c.mfi_protocols).collect()
            }
            DeviceDetail::Usb(u) => {
                item.vid = u.vid;
                item.pid = u.pid;
                item.interface_number = u.interface_number.map_or(-1, i32::from);
                serial = display_string(u.serial_number);
                path = u.device_name.map(string).transpose()?;
                metadata = Metadata::usb(u.interfaces);
                Vec::new()
            }
            DeviceDetail::Net(_) => Vec::new(),
            DeviceDetail::Serial(s) => {
                item.vid = s.vid.unwrap_or_default();
                item.pid = s.pid.unwrap_or_default();
                serial = display_string(s.serial_number);
                path = Some(string(s.path)?);
                Vec::new()
            }
        };
        let strings = uuids.into_iter().map(string).collect::<Result<Vec<_>>>()?;

        // All fallible conversions have finished. The device now takes ownership.
        item.id = id.into_raw();
        item.name = into_raw(name);
        item.serial_number = into_raw(serial);
        item.path = into_raw(path);
        if let Some(data) = manufacturer_data {
            item.manufacturer_data_len = data.len();
            item.manufacturer_data = owned_slice(data);
        }
        item.service_uuids_len = strings.len();
        if !strings.is_empty() || metadata.is_some() {
            // The private leading owner travels with the public UUID array, including
            // when C copies a device view. Public array indexing starts at slot one.
            let mut slots = Vec::with_capacity(strings.len() + 1);
            slots.push(metadata.map_or(ptr::null(), |m| Box::into_raw(m).cast()));
            slots.extend(strings.into_iter().map(|s| s.into_raw().cast_const()));
            item.service_uuids = owned_slice(slots).wrapping_add(1);
        }
        Ok(item)
    }
}
impl Drop for allblue_device_t {
    fn drop(&mut self) {
        // SAFETY: from_core gives each field sole ownership; C may only borrow these fields.
        unsafe {
            for p in [self.id, self.name, self.serial_number, self.path] {
                free_string(p);
            }
            if !self.manufacturer_data.is_null() {
                drop(take_slice(
                    self.manufacturer_data,
                    self.manufacturer_data_len,
                ));
            }
            if !self.service_uuids.is_null() {
                let slots = take_slice(self.service_uuids.sub(1), self.service_uuids_len + 1);
                if !slots[0].is_null() {
                    drop(Box::from_raw(slots[0].cast_mut().cast::<Metadata>()));
                }
                for &p in &slots[1..] {
                    free_string(p);
                }
            }
        }
    }
}

pub(crate) fn devices(items: Vec<allblue_device_t>) -> *mut allblue_device_t {
    owned_slice(items).cast_mut()
}

/// Release the unmodified array with its original count. NULL is accepted.
#[no_mangle]
pub unsafe extern "C" fn allblue_devices_free(p: *mut allblue_device_t, count: usize) {
    if !p.is_null() {
        crate::boundary::guard((), || {
            // SAFETY: caller returns the original allocation and exact count once.
            drop(unsafe { take_slice(p, count) });
            Ok(())
        });
    }
}
