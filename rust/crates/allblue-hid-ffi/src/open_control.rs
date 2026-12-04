use crate::abi::{allblue_hid_device_t, allblue_hid_open_retry_t, allblue_hid_status_t};
use crate::boundary::{handle, invalid, output, status};
use allblue_hid::{HidOpenControl, OpenRetry};
use std::{
    ffi::{c_char, CStr},
    ptr,
    time::Duration,
};

#[allow(non_camel_case_types)]
pub struct allblue_hid_open_control_t(HidOpenControl);

/// Start the deadline before access or device selection. Null retry selects one attempt.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_control_new(
    retry: *const allblue_hid_open_retry_t,
    out: *mut *mut allblue_hid_open_control_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides a writable pointer slot and a readable size-prefixed input.
        unsafe {
            output(out, ptr::null_mut())?;
            let retry = if retry.is_null() {
                None
            } else {
                if retry.cast::<u32>().read() < size_of::<allblue_hid_open_retry_t>() as u32 {
                    return Err(invalid("HID open retry structure is too small"));
                }
                let r = &*retry;
                Some(OpenRetry {
                    max_attempts: r.max_attempts,
                    delay: Duration::from_millis(r.delay_ms.into()),
                    timeout: Duration::from_millis(r.timeout_ms.into()),
                })
            };
            let control = HidOpenControl::new(retry)?;
            output(
                out,
                Box::into_raw(Box::new(allblue_hid_open_control_t(control))),
            )
        }
    })
}

/// Remaining milliseconds rounded up, UINT32_MAX for unbounded, zero on error.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_control_remaining(
    control: *const allblue_hid_open_control_t,
    ms: *mut u32,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller borrows a live handle and a writable u32.
        unsafe {
            output(ms, 0)?;
            let remaining = handle(control)?.0.remaining()?.map_or(u32::MAX, |t| {
                t.as_nanos().div_ceil(1_000_000).min(u32::MAX as u128) as u32
            });
            output(ms, remaining)
        }
    })
}
/// Wake a concurrent open or retry delay.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_control_cancel(
    control: *const allblue_hid_open_control_t,
) {
    status(|| {
        // SAFETY: the caller keeps the handle live throughout cancellation.
        if let Some(control) = unsafe { control.as_ref() } {
            control.0.cancel();
        }
        Ok(())
    });
}
/// Free once all concurrent calls using this handle have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_control_free(control: *mut allblue_hid_open_control_t) {
    if !control.is_null() {
        // SAFETY: caller returns the original allocation once without outstanding borrows.
        drop(unsafe { Box::from_raw(control) });
    }
}
/// Select one exact ID or path under the control's budget.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_with_control(
    key: *const c_char,
    control: *const allblue_hid_open_control_t,
    out: *mut *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides writable output, a live control and a borrowed NUL-terminated ID.
        unsafe {
            output(out, ptr::null_mut())?;
            if key.is_null() {
                return Err(invalid("Missing device ID"));
            }
            let key = CStr::from_ptr(key)
                .to_str()
                .map_err(|_| invalid("Invalid UTF-8 device ID"))?;
            let device = handle(control)?.0.open(key)?;
            output(out, Box::into_raw(crate::device::Device::new(device)))
        }
    })
}
/// Duplicate an already granted Android USB descriptor before starting the bounded open.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_android_fd_with_control(
    fd: i32,
    interface_number: u8,
    control: *const allblue_hid_open_control_t,
    out: *mut *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller supplies writable output and a live control.
        let control = unsafe {
            output(out, ptr::null_mut())?;
            handle(control)?
        };
        if fd < 0 {
            return Err(invalid("Invalid USB file descriptor"));
        }
        control.0.remaining()?;
        #[cfg(target_os = "android")]
        {
            // SAFETY: caller keeps its granted descriptor live through this call.
            let owned = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
            let device = control.0.open_android_fd(owned, interface_number)?;
            // SAFETY: the validated output slot receives a fresh owned device.
            unsafe { output(out, Box::into_raw(crate::device::Device::new(device))) }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = interface_number;
            Err(crate::boundary::error(
                allblue_hid::HidErrorCode::Unsupported,
                "Android USB handoff unavailable on this system",
            ))
        }
    })
}
