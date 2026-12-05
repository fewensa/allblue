use crate::abi::*;
use allblue_core::{Error, ErrorCode, Result, WriteMode};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::default();
}

pub(crate) fn invalid(message: &'static str) -> Error {
    Error::new(ErrorCode::InvalidArg, message)
}

pub(crate) fn guard<T>(fallback: T, f: impl FnOnce() -> Result<T>) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(value)) => value,
        result => {
            let error = match result {
                Ok(Err(err)) => err,
                _ => Error::new(ErrorCode::Internal, "Internal panic"),
            };
            record(&error);
            fallback
        }
    }
}

fn record(err: &Error) {
    LAST_ERROR.with_borrow_mut(|text| {
        let mut bytes = err.to_string().into_bytes();
        for byte in &mut bytes {
            if *byte == 0 {
                *byte = b' ';
            }
        }
        *text = CString::new(bytes).unwrap_or_default();
    });
}

pub(crate) fn status(f: impl FnOnce() -> Result<()>) -> allblue_status_t {
    guard(ErrorCode::Internal as i32, || Ok(status_code(f())))
}

// All status-returning exports share the same success path and diagnostic recording.
#[inline(never)]
fn status_code(result: Result<()>) -> allblue_status_t {
    match result {
        Ok(()) => 0,
        Err(err) => {
            record(&err);
            err.code() as i32
        }
    }
}

#[no_mangle]
pub extern "C" fn allblue_abi_version() -> u32 {
    guard(0, || Ok(1))
}

/// Return available concrete transports as 1u << allblue_transport_t. Bit 0 is clear.
#[no_mangle]
pub extern "C" fn allblue_supported_transports() -> u32 {
    allblue_sdk::TRANSPORT_MASK
}

#[no_mangle]
pub extern "C" fn allblue_version_string() -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast())
    })
}

/// Borrowed diagnostic for the last failure on this thread. Copy before the next ABI call.
#[no_mangle]
pub extern "C" fn allblue_last_error_message() -> *const c_char {
    catch_unwind(|| LAST_ERROR.with_borrow(|text| text.as_ptr())).unwrap_or(std::ptr::null())
}

pub(crate) fn mode(value: i32) -> Result<WriteMode> {
    match value {
        0 => Ok(WriteMode::Default),
        1 => Ok(WriteMode::SinglePacket),
        2 => Ok(WriteMode::Chunked),
        3 => Ok(WriteMode::IvtFf03),
        1000 => Ok(WriteMode::CustomFlow),
        _ => Err(invalid("Unknown write mode")),
    }
}

/// Caller keeps the non-null handle live throughout its use.
pub(crate) unsafe fn handle<'a, T>(p: *const T) -> Result<&'a T> {
    // SAFETY: the ABI requires an aligned live handle; as_ref handles null.
    unsafe { p.as_ref() }.ok_or_else(|| invalid("Missing handle"))
}

/// The caller supplies aligned writable storage, which may be uninitialized.
pub(crate) unsafe fn output<T>(p: *mut T, value: T) -> Result<()> {
    if p.is_null() {
        return Err(invalid("Missing output pointer"));
    }
    // SAFETY: non-null output storage is writable for T by the call contract.
    unsafe { p.write(value) };
    Ok(())
}

pub(crate) unsafe fn input<'a>(p: *const u8, len: usize) -> Result<&'a [u8]> {
    if len == 0 {
        return Ok(&[]);
    }
    if p.is_null() || len > isize::MAX as usize {
        return Err(invalid("Invalid input buffer"));
    }
    // SAFETY: caller provides len readable bytes for the duration of this call.
    Ok(unsafe { std::slice::from_raw_parts(p, len) })
}

pub(crate) unsafe fn buffer<'a>(p: *mut u8, len: usize) -> Result<&'a mut [u8]> {
    if len == 0 {
        return Ok(&mut []);
    }
    if p.is_null() || len > isize::MAX as usize {
        return Err(invalid("Invalid output buffer"));
    }
    // SAFETY: caller provides exclusive writable storage; initialize it before making a slice.
    unsafe {
        p.write_bytes(0, len);
        Ok(std::slice::from_raw_parts_mut(p, len))
    }
}

/// Read the declared prefix. Older callers default appended fields to zero.
pub(crate) unsafe fn versioned<T: Versioned>(p: *const T) -> Result<T> {
    if p.is_null() {
        return Err(invalid("Missing ABI structure"));
    }
    // SAFETY: the ABI requires at least a readable u32 size even for older structs.
    let bytes = unsafe { p.cast::<u32>().read_unaligned() } as usize;
    if bytes < T::V1_SIZE {
        return Err(invalid("Undersized ABI structure"));
    }
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: the caller initialized the advertised fields. Versioned permits zero
    // defaults beyond that prefix. Bytewise copying also preserves any padding.
    unsafe {
        std::ptr::copy_nonoverlapping(
            p.cast::<u8>(),
            value.as_mut_ptr().cast::<u8>(),
            bytes.min(size_of::<T>()),
        );
        Ok(value.assume_init())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Context(pub(crate) *mut c_void);
// SAFETY: foreign callbacks accept calls from arbitrary driver threads and own synchronization.
unsafe impl Send for Context {}
// SAFETY: registration requires user_data to remain valid through callback drain.
unsafe impl Sync for Context {}
impl Context {
    pub(crate) fn ptr(self) -> *mut c_void {
        self.0
    }
}
type Doorbell = Box<dyn Fn() + Send + Sync>;
pub(crate) fn doorbell(
    cb: allblue_doorbell_fn,
    ctx: Context,
) -> (Arc<AtomicBool>, Option<Doorbell>) {
    let enabled = Arc::new(AtomicBool::new(true));
    let active = enabled.clone();
    let bell = cb.map(|f| {
        Box::new(move || {
            if active.load(Ordering::Acquire) {
                f(ctx.ptr());
            }
        }) as Doorbell
    });
    (enabled, bell)
}

#[cfg(any(feature = "net", feature = "classic"))]
pub(crate) fn overflow(value: usize) -> Result<allblue_core::OverflowPolicy> {
    use allblue_core::OverflowPolicy::*;
    match value {
        0 | 1 => Ok(Block),
        2 => Ok(DropOldest),
        3 => Ok(DropNewest),
        _ => Err(invalid("Invalid overflow policy")),
    }
}
