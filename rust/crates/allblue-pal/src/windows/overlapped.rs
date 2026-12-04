use super::OwnedHandle;
use crate::PalError;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, IntoRawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{
        ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, ERROR_TIMEOUT, FALSE, TRUE, WAIT_FAILED,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_OVERLAPPED},
    System::{
        Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE},
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
    },
};

#[derive(Debug)]
pub struct OverlappedEvent(OwnedHandle);

impl OverlappedEvent {
    /// Creates a fresh, unsignaled manual-reset completion event for one operation.
    pub fn new() -> Result<Self, PalError> {
        // SAFETY: null requests default security and an unnamed event; both flags are valid.
        let raw = unsafe { CreateEventW(null(), TRUE, FALSE, null()) };
        if raw.is_null() {
            return Err(PalError::from_io(
                "create kernel event",
                io::Error::last_os_error(),
            ));
        }
        // SAFETY: CreateEventW transferred one new handle that must be closed with CloseHandle.
        unsafe { OwnedHandle::from_raw(raw) }.map(Self)
    }
}

impl AsHandle for OverlappedEvent {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

/// A sticky cancellation event shared by pending operations.
#[derive(Debug)]
pub struct CancelToken(OverlappedEvent);

impl CancelToken {
    pub fn new() -> Result<Self, PalError> {
        OverlappedEvent::new().map(Self)
    }

    pub fn cancel(&self) -> Result<(), PalError> {
        // SAFETY: the event stays open through the borrowed self.
        if unsafe { SetEvent(self.0.as_handle().as_raw_handle()) } == FALSE {
            return Err(PalError::from_io(
                "signal cancellation",
                io::Error::last_os_error(),
            ));
        }
        Ok(())
    }
}

/// Wait for a submitted operation, cancelling and draining it if the wait is interrupted.
/// A successful transfer wins a race with cancellation or timeout.
///
/// # Safety
/// `overlapped` must point to a submitted OVERLAPPED on `handle`, with `event` as
/// its private completion event. Its address and buffer must remain valid and
/// exclusively available to the OS for this entire call. No other code may signal
/// or reset the event, reuse the record, or close the handles.
pub unsafe fn wait_overlapped_or_cancel(
    handle: BorrowedHandle<'_>,
    overlapped: *mut OVERLAPPED,
    event: &OverlappedEvent,
    cancel: &CancelToken,
    timeout: Option<Duration>,
) -> Result<usize, PalError> {
    // SAFETY: this wrapper forwards the same submitted operation and its lifetime contract.
    unsafe { wait_for_transfer(handle, overlapped, event, cancel, timeout, None) }
}

unsafe fn wait_for_transfer(
    handle: BorrowedHandle<'_>,
    overlapped: *mut OVERLAPPED,
    event: &OverlappedEvent,
    cancel: &CancelToken,
    timeout: Option<Duration>,
    write_cancel: Option<&dyn Fn() -> bool>,
) -> Result<usize, PalError> {
    let handles = [
        event.as_handle().as_raw_handle(),
        cancel.0.as_handle().as_raw_handle(),
    ];
    let start = Instant::now();
    let interrupted = loop {
        let ms = timeout.map_or(INFINITE, |limit| {
            let ns = limit.saturating_sub(start.elapsed()).as_nanos();
            ns.div_ceil(1_000_000).min(u128::from(INFINITE - 1)) as u32
        });
        let ms = if let Some(is_cancelled) = write_cancel {
            if is_cancelled() {
                break Some(PalError {
                    os_code: Some(ERROR_OPERATION_ABORTED as i32),
                    context: "output write cancelled",
                });
            }
            ms.min(25)
        } else {
            ms
        };
        // SAFETY: the array contains two live, distinct kernel events borrowed for this call.
        let status = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), FALSE, ms) };
        match status {
            WAIT_OBJECT_0 => break None,
            n if n == WAIT_OBJECT_0 + 1 => {
                break Some(PalError {
                    os_code: Some(ERROR_OPERATION_ABORTED as i32),
                    context: "operation cancelled",
                })
            }
            WAIT_TIMEOUT if timeout.is_none_or(|limit| start.elapsed() < limit) => continue,
            WAIT_TIMEOUT => {
                break Some(PalError {
                    os_code: Some(ERROR_TIMEOUT as i32),
                    context: "operation timed out",
                })
            }
            WAIT_FAILED => {
                break Some(PalError::from_io(
                    "wait for completion",
                    io::Error::last_os_error(),
                ))
            }
            _ => break Some(PalError::new("unexpected completion wait status")),
        }
    };
    if interrupted.is_some() {
        // SAFETY: this targets the caller's single submitted operation. Even if it
        // has already completed, we must still collect the result below.
        unsafe { CancelIoEx(handle.as_raw_handle(), overlapped) };
    }
    let mut transferred = 0;
    // SAFETY: the contract keeps the handle, record, private event and buffer alive.
    // TRUE waits for terminal completion even when cancellation is still in flight.
    let ok =
        unsafe { GetOverlappedResult(handle.as_raw_handle(), overlapped, &mut transferred, TRUE) };
    if ok != FALSE {
        return Ok(transferred as usize);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) {
        if let Some(reason) = interrupted {
            return Err(reason);
        }
    }
    Err(PalError::from_io("complete overlapped operation", error))
}

type TrackedWrite<'a> = (&'a dyn Fn() -> bool, &'a mut dyn FnMut());

/// Interruptible reads and writes for stream devices opened with FILE_FLAG_OVERLAPPED.
pub struct Win32OverlappedStream(OwnedHandle);

impl AsHandle for Win32OverlappedStream {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

impl Win32OverlappedStream {
    /// Open an existing stream device for interruptible reads, writes, or both.
    pub fn open(path: impl AsRef<Path>, read: bool, write: bool) -> Result<Self, PalError> {
        let file = OpenOptions::new()
            .read(read)
            .write(write)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)
            .map_err(|error| PalError::from_io("open overlapped stream", error))?;
        // SAFETY: into_raw_handle transfers sole ownership of a live file handle.
        let handle = unsafe { OwnedHandle::from_raw(file.into_raw_handle()) }?;
        Ok(Self(handle))
    }

    /// # Safety
    /// The handle must be a stream opened for overlapped I/O. Its completion
    /// notification mode must signal the supplied per-operation event normally.
    pub unsafe fn new(handle: OwnedHandle) -> Self {
        Self(handle)
    }

    pub fn read(
        &self,
        buf: &mut [u8],
        cancel: &CancelToken,
        timeout: Option<Duration>,
    ) -> Result<usize, PalError> {
        self.transfer(cancel, timeout, None, |handle, op| {
            // SAFETY: buf is exclusively borrowed until transfer drains this operation.
            unsafe {
                ReadFile(
                    handle.as_raw_handle(),
                    buf.as_mut_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    null_mut(),
                    op,
                )
            }
        })
    }

    pub fn write(
        &self,
        buf: &[u8],
        cancel: &CancelToken,
        timeout: Option<Duration>,
    ) -> Result<usize, PalError> {
        self.write_inner(buf, cancel, timeout, None)
    }

    /// Submit a single output, then drain the same OVERLAPPED if the write cutoff
    /// or device shutdown interrupts it. The device-wide token is never signalled here.
    pub fn write_tracked(
        &self,
        buf: &[u8],
        cancel: &CancelToken,
        timeout: Option<Duration>,
        write_cancel: &AtomicBool,
        on_submitted: &mut dyn FnMut(),
    ) -> Result<usize, PalError> {
        self.write_tracked_with_cancel(
            buf,
            cancel,
            timeout,
            &|| write_cancel.load(Ordering::Acquire),
            on_submitted,
        )
    }

    /// Like `write_tracked`, using a cancellation predicate owned by the caller.
    /// The predicate runs just before submission and while completion is pending.
    pub fn write_tracked_with_cancel(
        &self,
        buf: &[u8],
        cancel: &CancelToken,
        timeout: Option<Duration>,
        is_cancelled: &dyn Fn() -> bool,
        on_submitted: &mut dyn FnMut(),
    ) -> Result<usize, PalError> {
        self.write_inner(buf, cancel, timeout, Some((is_cancelled, on_submitted)))
    }

    fn write_inner(
        &self,
        buf: &[u8],
        cancel: &CancelToken,
        timeout: Option<Duration>,
        tracked: Option<TrackedWrite<'_>>,
    ) -> Result<usize, PalError> {
        self.transfer(cancel, timeout, tracked, |handle, op| {
            // SAFETY: buf stays readable and immutably borrowed until transfer completes.
            unsafe {
                WriteFile(
                    handle.as_raw_handle(),
                    buf.as_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    null_mut(),
                    op,
                )
            }
        })
    }

    fn transfer(
        &self,
        cancel: &CancelToken,
        timeout: Option<Duration>,
        tracked: Option<TrackedWrite<'_>>,
        submit: impl FnOnce(BorrowedHandle<'_>, *mut OVERLAPPED) -> i32,
    ) -> Result<usize, PalError> {
        let event = OverlappedEvent::new()?;
        // SAFETY: the ABI requires OVERLAPPED reserved fields and stream offsets to start at zero.
        let mut op: OVERLAPPED = unsafe { std::mem::zeroed() };
        op.hEvent = event.as_handle().as_raw_handle();
        let pointer = std::ptr::addr_of_mut!(op);
        let handle = self.0.as_handle();
        if tracked
            .as_ref()
            .is_some_and(|(is_cancelled, _)| is_cancelled())
        {
            return Err(PalError {
                os_code: Some(ERROR_OPERATION_ABORTED as i32),
                context: "output write cancelled",
            });
        }
        if submit(handle, pointer) == FALSE {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(PalError::from_io("submit overlapped operation", error));
            }
        }
        let wait = |is_cancelled| {
            // SAFETY: the submitted record stays at the same stack address and its event
            // is private. The enclosing read/write retains the buffer until this returns.
            unsafe { wait_for_transfer(handle, pointer, &event, cancel, timeout, is_cancelled) }
        };
        let Some((is_cancelled, notify)) = tracked else {
            return wait(None);
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            notify();
            wait(Some(is_cancelled))
        })) {
            Ok(result) => result,
            Err(panic) => {
                // Both the submission callback and cancellation predicate can unwind.
                // SAFETY: zero timeout cancels and drains this still-live operation.
                let _ = unsafe {
                    wait_for_transfer(handle, pointer, &event, cancel, Some(Duration::ZERO), None)
                };
                std::panic::resume_unwind(panic);
            }
        }
    }
}
