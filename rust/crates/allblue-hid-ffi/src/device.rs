use crate::abi::*;
use crate::boundary::{error, handle, invalid, output, status};
use crate::info::snapshot;
use crate::pump::{lock, Pump};
use allblue_hid::{ALLBlueHidDevice, HidErrorCode, HidResult};
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr};
use std::ptr;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Watches {
    pub closed: bool,
    pub next: u64,
    pub pumps: BTreeMap<u64, Pump>,
}

pub struct Device {
    pub(crate) core: ALLBlueHidDevice,
    pub(crate) custom: Option<std::sync::Arc<crate::custom::Driver>>,
    pub(crate) watches: Mutex<Watches>,
}
impl Device {
    pub(crate) fn new(core: ALLBlueHidDevice) -> Box<Self> {
        Box::new(Self {
            core,
            custom: None,
            watches: Mutex::default(),
        })
    }
    fn close(&self) -> HidResult<()> {
        let pumps: Vec<_> = {
            let mut state = lock(&self.watches);
            state.closed = true;
            state.pumps.values().cloned().collect()
        };
        for pump in &pumps {
            pump.disable();
        }
        let result = self.core.close();
        if let Some(driver) = &self.custom {
            driver.stop();
        }
        // Nested cancellations may meet each other on two callback threads.
        // Leave those stacks to unwind; every external close still drains them.
        if !pumps.iter().any(Pump::is_current) {
            for pump in pumps {
                pump.drain();
            }
            lock(&self.watches).pumps.clear();
        }
        result
    }
}

pub(crate) unsafe fn buffer<'a>(p: *mut u8, n: usize) -> HidResult<&'a mut [u8]> {
    if n == 0 {
        return Ok(&mut []);
    }
    if p.is_null() || n > isize::MAX as usize {
        return Err(invalid("Invalid report buffer"));
    }
    // SAFETY: caller provides n writable bytes. Initialize before borrowing as a Rust slice.
    unsafe {
        p.write_bytes(0, n);
        Ok(std::slice::from_raw_parts_mut(p, n))
    }
}
pub(crate) unsafe fn data<'a>(p: *const u8, n: usize) -> HidResult<&'a [u8]> {
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() || n > isize::MAX as usize {
        return Err(invalid("Invalid report payload"));
    }
    // SAFETY: caller provides n initialized bytes for this call.
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}

/// Open an exact UTF-8 device ID or path obtained from discovery.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open(
    device_id_or_path: *const c_char,
    out_dev: *mut *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller supplies writable handle storage.
        unsafe {
            output(out_dev, ptr::null_mut())?;
        }
        if device_id_or_path.is_null() {
            return Err(invalid("Missing device ID"));
        }
        // SAFETY: the caller keeps the NUL-terminated string readable during open.
        let key = unsafe { CStr::from_ptr(device_id_or_path) }
            .to_str()
            .map_err(|_| invalid("Invalid UTF-8 device ID"))?;
        let info = snapshot()?
            .into_iter()
            .find(|d| d.path == key || d.id == key)
            .ok_or_else(|| error(HidErrorCode::NotFound, "HID device not found"))?;
        let handle = Device::new(ALLBlueHidDevice::open(&info)?);
        // SAFETY: the validated output slot receives a new device allocation.
        unsafe { output(out_dev, Box::into_raw(handle)) }
    })
}

/// On Android, open a granted USB connection's HID interface. Keep fd valid
/// during this call. The device owns a duplicate until close.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_android_fd(
    fd: i32,
    interface_number: u8,
    out_dev: *mut *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe {
            output(out_dev, ptr::null_mut())?;
        }
        if fd < 0 {
            return Err(invalid("Invalid USB file descriptor"));
        }
        #[cfg(target_os = "android")]
        {
            // SAFETY: the Android host keeps its granted descriptor live through this call.
            let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
            let core = allblue_hid::backend::android_hid::open_fd(fd, interface_number)?;
            // SAFETY: the validated output slot receives a fresh owned handle.
            unsafe { output(out_dev, Box::into_raw(Device::new(core))) }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = interface_number;
            Err(error(
                HidErrorCode::Unsupported,
                "Android USB handoff unavailable on this system",
            ))
        }
    })
}

/// Close idempotently and wake readers. The handle remains live until free.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_close(dev: *mut allblue_hid_device_t) -> allblue_hid_status_t {
    // SAFETY: caller borrows a live handle during shutdown.
    status(|| unsafe { handle(dev)? }.close())
}
/// Release once after close and after other calls using this handle have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_free(dev: *mut allblue_hid_device_t) {
    status(|| {
        if !dev.is_null() {
            // SAFETY: caller relinquishes the original device allocation.
            let owned = unsafe { Box::from_raw(dev) };
            owned.close()?;
        }
        Ok(())
    });
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_write_output_report(
    dev: *mut allblue_hid_device_t,
    report_id: u8,
    payload: *const u8,
    len: usize,
    out_written: *mut usize,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller holds the device and supplies disjoint input and output storage.
        unsafe {
            output(out_written, 0)?;
            let n = handle(dev)?
                .core
                .write_output_report(report_id, data(payload, len)?)?;
            output(out_written, n)
        }
    })
}
/// Negative one waits indefinitely, zero polls, and a positive timeout is in milliseconds.
/// A short destination leaves the report queued for retry.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_read_input_report(
    dev: *mut allblue_hid_device_t,
    out_report_id: *mut u8,
    buf: *mut u8,
    cap: usize,
    timeout_ms: i64,
    out_len: *mut usize,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller supplies independent writable outputs and keeps the device live.
        unsafe {
            output(out_report_id, 0)?;
            output(out_len, 0)?;
            let timeout = match timeout_ms {
                -1 => None,
                0.. => Some(Duration::from_millis(timeout_ms as u64)),
                _ => return Err(invalid("Invalid read timeout")),
            };
            let (id, n) = handle(dev)?
                .core
                .read_input_report(buffer(buf, cap)?, timeout)?;
            output(out_report_id, id)?;
            output(out_len, n)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_clear_read_buffer(
    dev: *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    // SAFETY: caller borrows a live handle throughout the call.
    status(|| unsafe { handle(dev)? }.core.clear_read_buffer())
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_send_feature_report(
    dev: *mut allblue_hid_device_t,
    report_id: u8,
    payload: *const u8,
    len: usize,
) -> allblue_hid_status_t {
    // SAFETY: caller holds the device and its readable input through the call.
    status(|| unsafe {
        handle(dev)?
            .core
            .send_feature_report(report_id, data(payload, len)?)
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_get_feature_report(
    dev: *mut allblue_hid_device_t,
    report_id: u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller holds the device and supplies two disjoint writable outputs.
        unsafe {
            output(out_len, 0)?;
            let n = handle(dev)?
                .core
                .get_feature_report(report_id, buffer(buf, cap)?)?;
            output(out_len, n)
        }
    })
}
