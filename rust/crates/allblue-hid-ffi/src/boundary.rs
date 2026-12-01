use crate::abi::allblue_hid_status_t;
use allblue_hid::{HidError, HidErrorCode, HidResult};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::default();
}

pub(crate) fn error(code: HidErrorCode, message: &str) -> HidError {
    HidError {
        code,
        message: message.into(),
        os_error: None,
    }
}
pub(crate) fn invalid(message: &str) -> HidError {
    error(HidErrorCode::InvalidArg, message)
}

pub(crate) fn status(f: impl FnOnce() -> HidResult<()>) -> allblue_hid_status_t {
    let result = catch_unwind(AssertUnwindSafe(f));
    let err = match result {
        Ok(Ok(())) => return 0,
        Ok(Err(err)) => err,
        Err(_) => error(HidErrorCode::Internal, "HID operation panicked"),
    };
    LAST_ERROR.with_borrow_mut(|text| {
        *text = CString::new(err.message.replace('\0', " ")).unwrap_or_default();
    });
    err.code as i32
}

/// Last failure on this thread. Copy before the next HID call on this thread.
#[no_mangle]
pub extern "C" fn allblue_hid_last_error_message() -> *const c_char {
    catch_unwind(|| LAST_ERROR.with_borrow(|text| text.as_ptr())).unwrap_or(c"HID error".as_ptr())
}

pub(crate) unsafe fn handle<'a, T>(p: *const T) -> HidResult<&'a T> {
    // SAFETY: the caller keeps non-null handles aligned and live during the call.
    unsafe { p.as_ref() }.ok_or_else(|| invalid("Missing HID handle"))
}
pub(crate) unsafe fn output<T>(p: *mut T, value: T) -> HidResult<()> {
    if p.is_null() {
        return Err(invalid("Missing output pointer"));
    }
    // SAFETY: the caller provides aligned, writable output storage.
    unsafe { p.write(value) };
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct Context(pub *mut c_void);
// SAFETY: callers provide a context usable on arbitrary callback threads until close drains.
unsafe impl Send for Context {}
// SAFETY: the C vtable contract requires synchronization for concurrent driver calls.
unsafe impl Sync for Context {}
impl Context {
    pub(crate) fn ptr(self) -> *mut c_void {
        self.0
    }
}
