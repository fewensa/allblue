//! Radio-free fixtures for transport and ABI tests.
use super::ErrorCode;
use super::{Dispatch, Emit, HostVTable, RawRequest};
use std::ffi::c_void;
use std::sync::OnceLock;

type Handler = dyn Fn(&Call<'_>) -> Response + Send + Sync;
static HANDLER: OnceLock<Box<Handler>> = OnceLock::new();

pub struct Call<'a> {
    pub request: &'a RawRequest,
    pub text: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Default)]
pub struct Response {
    status: i32,
    value: i64,
    uuid: Option<[u8; 16]>,
    data: Vec<u8>,
}

impl Response {
    pub fn value(value: i64) -> Self {
        Self {
            value,
            ..Self::default()
        }
    }

    pub fn error(code: ErrorCode) -> Self {
        Self {
            status: code as i32,
            ..Self::default()
        }
    }

    pub fn bytes(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: data.into(),
            ..Self::default()
        }
    }

    pub fn notification(uuid: [u8; 16], data: impl Into<Vec<u8>>) -> Self {
        Self {
            uuid: Some(uuid),
            data: data.into(),
            ..Self::default()
        }
    }
}

unsafe extern "C" fn dispatch(
    _: *mut c_void,
    req: *const RawRequest,
    emit: Emit,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: Host::dispatch borrows the request and its slices until return.
    let req = unsafe { &*req };
    // SAFETY: the two pointers are generated from live Rust slices.
    let (text, bytes) = unsafe {
        (
            std::slice::from_raw_parts(req.text, req.text_len),
            std::slice::from_raw_parts(req.data, req.data_len),
        )
    };
    let Some(handler) = HANDLER.get() else {
        return ErrorCode::Internal as i32;
    };
    let response = handler(&Call {
        request: req,
        text: std::str::from_utf8(text).unwrap_or_default(),
        bytes,
    });
    if response.status == 0 {
        // SAFETY: ctx is live during dispatch and both reply slices live through emit.
        unsafe {
            emit(
                ctx,
                response.value,
                response
                    .uuid
                    .as_ref()
                    .map_or(std::ptr::null(), |v| v.as_ptr()),
                response.data.as_ptr(),
                response.data.len(),
            );
        }
    }
    response.status
}

pub fn table(handler: impl Fn(&Call<'_>) -> Response + Send + Sync + 'static) -> HostVTable {
    assert!(HANDLER.set(Box::new(handler)).is_ok());
    HostVTable {
        struct_size: size_of::<HostVTable>(),
        abi_version: 1,
        context: std::ptr::null_mut(),
        dispatch: Some(dispatch as Dispatch),
    }
}

pub fn install(handler: impl Fn(&Call<'_>) -> Response + Send + Sync + 'static) {
    let table = table(handler);
    // SAFETY: the fixture dispatcher is static and the table is valid for this registration.
    assert_eq!(unsafe { super::register(&table) }, 0);
}

pub fn wait_until(test: impl Fn() -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !test() {
        assert!(
            std::time::Instant::now() < end,
            "mock host event was not observed"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub fn idle() -> Response {
    std::thread::sleep(std::time::Duration::from_millis(5));
    Response::error(ErrorCode::Timeout)
}
