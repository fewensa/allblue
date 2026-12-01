use crate::abi::{allblue_hid_filter_fn, allblue_hid_info_t, allblue_hid_status_t};
use crate::boundary::{invalid, output, status};
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidResult};
use std::ffi::{c_char, c_void, CString};
use std::ptr;

impl allblue_hid_info_t {
    pub(crate) fn owned(d: ALLBlueHidInfo) -> HidResult<Self> {
        fn string(value: Option<String>) -> HidResult<*const c_char> {
            value
                .map(CString::new)
                .transpose()
                .map(|s| s.map_or(ptr::null(), |s| s.into_raw()))
                .map_err(|_| invalid("NUL in device metadata"))
        }
        let mut item = Self {
            struct_size: size_of::<Self>() as u32,
            id: ptr::null(),
            path: ptr::null(),
            vid: d.vid,
            pid: d.pid,
            release_number: d.release_number,
            usage_page: d.usage_page,
            usage: d.usage,
            bus_type: d.bus_type as i32,
            serial_number: ptr::null(),
            manufacturer: ptr::null(),
            product: ptr::null(),
            max_input_report_len: d.max_input_report_len,
            max_output_report_len: d.max_output_report_len,
            max_feature_report_len: d.max_feature_report_len,
        };
        item.id = string(Some(d.id))?;
        item.path = string(Some(d.path))?;
        item.serial_number = string(d.serial_number)?;
        item.manufacturer = string(d.manufacturer)?;
        item.product = string(d.product)?;
        Ok(item)
    }
}
impl Drop for allblue_hid_info_t {
    fn drop(&mut self) {
        for p in [
            self.id,
            self.path,
            self.serial_number,
            self.manufacturer,
            self.product,
        ] {
            if !p.is_null() {
                // SAFETY: each field is uniquely owned and C only borrows its string.
                drop(unsafe { CString::from_raw(p.cast_mut()) });
            }
        }
    }
}

pub(crate) fn snapshot() -> HidResult<Vec<ALLBlueHidInfo>> {
    ALLBlueHidDevice::devices(None::<fn(&ALLBlueHidInfo) -> bool>)
}
pub(crate) fn list(items: Vec<allblue_hid_info_t>) -> *mut allblue_hid_info_t {
    if items.is_empty() {
        ptr::null_mut()
    } else {
        Box::into_raw(items.into_boxed_slice()).cast()
    }
}

/// Return an owned snapshot. Filter arguments are borrowed during each call.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_devices(
    filter: allblue_hid_filter_fn,
    user_data: *mut c_void,
    out_list: *mut *mut allblue_hid_info_t,
    out_count: *mut usize,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: the caller provides distinct writable output slots.
        unsafe {
            output(out_list, ptr::null_mut())?;
            output(out_count, 0)?;
        }
        let mut items = Vec::new();
        for d in snapshot()? {
            let item = allblue_hid_info_t::owned(d)?;
            if filter.is_none_or(|f| f(&item, user_data) != 0) {
                items.push(item);
            }
        }
        // SAFETY: the slots remain valid through return.
        unsafe {
            output(out_count, items.len())?;
            output(out_list, list(items))
        }
    })
}

/// Release the original list and its exact count once. NULL is accepted.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_devices_free(p: *mut allblue_hid_info_t, count: usize) {
    status(|| {
        if !p.is_null() {
            // SAFETY: p and count identify the original boxed slice returned by the library.
            drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(p, count)) });
        }
        Ok(())
    });
}
