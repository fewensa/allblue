use crate::PalError;
use std::os::windows::io::{
    AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle as StdOwnedHandle,
};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};

/// An exclusively owned kernel handle that is closed on drop.
#[derive(Debug)]
pub struct OwnedHandle(StdOwnedHandle);

impl OwnedHandle {
    /// Adopt a kernel handle returned by a native operation.
    ///
    /// # Safety
    /// Except for NULL and INVALID_HANDLE_VALUE, the caller must transfer a live,
    /// exclusively owned handle whose required destructor is CloseHandle.
    pub unsafe fn from_raw(raw: HANDLE) -> Result<Self, PalError> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            return Err(PalError::new("invalid kernel handle"));
        }
        // SAFETY: the caller transferred sole ownership of a CloseHandle-compatible handle.
        Ok(Self(unsafe { StdOwnedHandle::from_raw_handle(raw) }))
    }
}

impl AsHandle for OwnedHandle {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}
