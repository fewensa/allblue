use crate::boundary::invalid;
use allblue_core::Result;
use std::ffi::{c_char, CStr};

/// The foreign caller keeps every non-null string readable and terminated until open returns.
pub(super) unsafe fn string(p: *const c_char) -> Result<Option<String>> {
    if p.is_null() {
        return Ok(None);
    }
    // SAFETY: the open call borrows a terminated string for the duration of this copy.
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map(|s| Some(s.to_owned()))
        .map_err(|_| invalid("Expected a UTF-8 string"))
}

pub(super) fn capacity(value: usize) -> usize {
    if value == 0 {
        allblue_core::DEFAULT_RING_CAPACITY
    } else {
        value
    }
}
