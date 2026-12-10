//! Pure-C host boundary shared by HarmonyOS transports.
mod error;
pub use error::{Error, ErrorCode, Result};
pub mod usb;
pub use serde_json::Value;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
#[repr(u32)]
pub enum Op {
    Probe = 1,
    Access = 2,
    Close = 3,
    Cancel = 4,
    ScanNext = 5,
    BleState = 16,
    BleList = 17,
    BleScan = 18,
    BleConnect = 19,
    BleServices = 20,
    BleMtu = 21,
    BleSubscribe = 22,
    BleNotifyNext = 23,
    BleRead = 24,
    BleWrite = 25,
    BleRssi = 26,
    ClassicList = 32,
    ClassicScan = 33,
    ClassicPair = 34,
    ClassicConnect = 35,
    ClassicRead = 36,
    ClassicWrite = 37,
    UsbList = 48,
    UsbRight = 49,
    UsbConnect = 50,
    UsbClaim = 51,
    UsbRelease = 52,
    UsbControl = 53,
    UsbBulk = 54,
    UsbInterrupt = 55,
    UsbSetConfiguration = 56,
    SerialList = 64,
    SerialOpen = 65,
    SerialRead = 66,
    SerialWrite = 67,
    SerialControl = 68,
    NetBindProcess = 80,
    NetWifiInfo = 81,
    NetUnbindProcess = 82,
}

pub const CAP_BLE: i64 = 1 << 0;
pub const CAP_CLASSIC: i64 = 1 << 1;
pub const CAP_USB: i64 = 1 << 2;
pub const CAP_USB_INTERRUPT: i64 = 1 << 3;
pub const CAP_NATIVE_SERIAL: i64 = 1 << 4;
pub const CAP_NETWORK: i64 = 1 << 5;
pub const IO_POLL: Duration = Duration::from_millis(250);
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_METADATA: usize = 16 * 1024 * 1024;

#[repr(C)]
pub struct RawRequest {
    pub struct_size: usize,
    pub operation: u32,
    pub timeout_ms: u32,
    pub handle: u64,
    pub flags: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub arg2: u32,
    pub arg3: u64,
    pub text: *const u8,
    pub text_len: usize,
    pub data: *const u8,
    pub data_len: usize,
    pub read_limit: usize,
    pub uuid: [u8; 16],
}

pub type Emit = unsafe extern "C" fn(*mut c_void, i64, *const u8, *const u8, usize);
pub type Dispatch = unsafe extern "C" fn(*mut c_void, *const RawRequest, Emit, *mut c_void) -> i32;

#[repr(C)]
pub struct HostVTable {
    pub struct_size: usize,
    pub abi_version: u32,
    pub context: *mut c_void,
    pub dispatch: Option<Dispatch>,
}

#[derive(Clone, Copy)]
pub struct Host {
    context: *mut c_void,
    dispatch: Dispatch,
}

// SAFETY: registration requires a process-lifetime context callable concurrently.
unsafe impl Send for Host {}
// SAFETY: registration requires the dispatcher to synchronize its own context.
unsafe impl Sync for Host {}

static HOST: OnceLock<Host> = OnceLock::new();

/// # Safety
/// The table must have the readable prefix indicated by its size. Its callback
/// and context must be valid for concurrent native calls until process exit.
pub unsafe fn register(table: *const HostVTable) -> i32 {
    if table.is_null() || !table.is_aligned() {
        return ErrorCode::InvalidArg as i32;
    }
    // SAFETY: the caller provides at least the size field of an aligned table.
    if unsafe { table.cast::<usize>().read() } < std::mem::size_of::<HostVTable>() {
        return ErrorCode::InvalidArg as i32;
    }
    // SAFETY: size and alignment of the known prefix were checked.
    let table = unsafe { &*table };
    if table.abi_version != 1 {
        return ErrorCode::Unsupported as i32;
    }
    let Some(dispatch) = table.dispatch else {
        return ErrorCode::InvalidArg as i32;
    };
    match HOST.set(Host {
        context: table.context,
        dispatch,
    }) {
        Ok(()) => 0,
        Err(_) => ErrorCode::Busy as i32,
    }
}

pub fn host() -> Result<Host> {
    HOST.get()
        .copied()
        .ok_or_else(|| Error::new(ErrorCode::Unsupported, "HarmonyOS host is not registered"))
}

#[derive(Default)]
pub struct Request<'a> {
    pub timeout: Duration,
    pub flags: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub arg2: u32,
    pub arg3: u64,
    pub text: &'a str,
    pub data: &'a [u8],
    pub read_limit: usize,
    pub uuid: [u8; 16],
}

pub struct Reply {
    pub value: i64,
    pub uuid: Option<[u8; 16]>,
    pub data: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Result<Value> {
        serde_json::from_slice(&self.data).map_err(|e| invalid_reply(e.to_string()))
    }

    pub fn count(&self, len: usize) -> Result<usize> {
        usize::try_from(self.value)
            .ok()
            .filter(|n| *n <= len)
            .ok_or_else(|| invalid_reply("invalid write count"))
    }
}

pub fn invalid_reply(message: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("Invalid HarmonyOS host reply: {message}"),
    )
}

pub fn records(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid_reply("expected an array"))
}

pub fn identifier(value: &Value) -> Result<&str> {
    value["id"]
        .as_str()
        .filter(|id| !id.is_empty() && !id.contains('\0'))
        .ok_or_else(|| invalid_reply("invalid device ID"))
}

pub fn device_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .and_then(|text| text.split('\0').next())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub fn number<T: TryFrom<u64>>(value: &Value) -> Option<T> {
    T::try_from(value.as_u64()?).ok()
}

struct Capture {
    limit: usize,
    reply: Option<Reply>,
    invalid: bool,
}

unsafe extern "C" fn emit(
    ctx: *mut c_void,
    value: i64,
    uuid: *const u8,
    data: *const u8,
    len: usize,
) {
    // SAFETY: the host may emit synchronously, on this thread, only during dispatch.
    let capture = unsafe { &mut *ctx.cast::<Capture>() };
    if capture.reply.is_some() || len > capture.limit || (len != 0 && data.is_null()) {
        capture.invalid = true;
        return;
    }
    // SAFETY: the host guarantees that non-null UUID and data buffers are readable.
    let uuid = (!uuid.is_null()).then(|| unsafe { uuid.cast::<[u8; 16]>().read() });
    let data = if len == 0 {
        Vec::new()
    } else {
        // SAFETY: the host guarantees len readable bytes until emit returns.
        unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
    };
    capture.reply = Some(Reply { value, uuid, data });
}

impl Host {
    pub fn call(self, op: Op, req: Request<'_>) -> Result<Reply> {
        self.dispatch(op, 0, req)
    }

    pub fn capabilities(self) -> Result<i64> {
        Ok(self
            .call(
                Op::Probe,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .value)
    }

    pub fn open(self, op: Op, req: Request<'_>) -> Result<Handle> {
        self.open_with_close(op, req, Op::Close)
    }

    pub fn open_with_close(self, op: Op, req: Request<'_>, close: Op) -> Result<Handle> {
        let value = self.call(op, req)?.value;
        if value <= 0 {
            return Err(invalid_reply("missing handle"));
        }
        Ok(Handle {
            host: self,
            id: value as u64,
            closed: AtomicBool::new(false),
            close,
        })
    }

    fn dispatch(self, op: Op, handle: u64, req: Request<'_>) -> Result<Reply> {
        let raw = RawRequest {
            struct_size: std::mem::size_of::<RawRequest>(),
            operation: op as u32,
            timeout_ms: req.timeout.as_millis().min(u32::MAX as u128) as u32,
            handle,
            flags: req.flags,
            arg0: req.arg0,
            arg1: req.arg1,
            arg2: req.arg2,
            arg3: req.arg3,
            text: req.text.as_ptr(),
            text_len: req.text.len(),
            data: req.data.as_ptr(),
            data_len: req.data.len(),
            read_limit: req.read_limit,
            uuid: req.uuid,
        };
        let limit = match op {
            Op::BleNotifyNext
            | Op::BleRead
            | Op::ClassicRead
            | Op::SerialRead
            | Op::UsbControl
            | Op::UsbBulk
            | Op::UsbInterrupt => req.read_limit,
            _ => MAX_METADATA,
        };
        let mut capture = Capture {
            limit,
            reply: None,
            invalid: false,
        };
        // SAFETY: registration guarantees the host lifetime and synchronous reply contract.
        let status = unsafe {
            (self.dispatch)(
                self.context,
                &raw,
                emit,
                (&mut capture as *mut Capture).cast(),
            )
        };
        if status != 0 {
            return Err(Error::new(
                status_code(status),
                format!("HarmonyOS {op:?} failed ({status})"),
            ));
        }
        if capture.invalid {
            return Err(invalid_reply("invalid emit"));
        }
        Ok(capture.reply.unwrap_or(Reply {
            value: 0,
            uuid: None,
            data: Vec::new(),
        }))
    }
}

fn status_code(status: i32) -> ErrorCode {
    match status {
        -1 => ErrorCode::InvalidArg,
        -2 => ErrorCode::NotFound,
        -3 => ErrorCode::Permission,
        -4 => ErrorCode::Timeout,
        -5 => ErrorCode::Disconnected,
        -6 => ErrorCode::PacketTooBig,
        -7 => ErrorCode::Unsupported,
        -8 => ErrorCode::Busy,
        -9 => ErrorCode::Io,
        -11 => ErrorCode::Cancelled,
        _ => ErrorCode::Internal,
    }
}

pub struct Handle {
    host: Host,
    id: u64,
    closed: AtomicBool,
    close: Op,
}

impl Handle {
    pub fn is_live(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }

    pub fn call(&self, op: Op, req: Request<'_>) -> Result<Reply> {
        if !self.is_live() {
            return Err(Error::disconnected());
        }
        self.host.dispatch(op, self.id, req)
    }

    pub fn cancel(&self) -> Result<()> {
        self.call(Op::Cancel, Request::default()).map(drop)
    }

    pub fn close(&self) -> Result<()> {
        if self.closed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let result = self.host.dispatch(
            self.close,
            self.id,
            Request {
                timeout: COMMAND_TIMEOUT,
                ..Request::default()
            },
        );
        if result.is_err() && matches!(self.close, Op::NetUnbindProcess) {
            self.closed.store(false, Ordering::Release);
        }
        result.map(drop)
    }

    pub fn read(&self, op: Op, bytes: &mut [u8]) -> Result<usize> {
        let reply = self.call(
            op,
            Request {
                timeout: IO_POLL,
                read_limit: bytes.len(),
                ..Request::default()
            },
        )?;
        bytes[..reply.data.len()].copy_from_slice(&reply.data);
        Ok(reply.data.len())
    }

    pub fn write(&self, op: Op, bytes: &[u8]) -> Result<usize> {
        self.call(
            op,
            Request {
                timeout: COMMAND_TIMEOUT,
                data: bytes,
                ..Request::default()
            },
        )?
        .count(bytes.len())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[doc(hidden)]
#[cfg(feature = "ohos-host")]
pub mod testing;
