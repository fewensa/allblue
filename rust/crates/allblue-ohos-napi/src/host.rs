use std::collections::BTreeMap;
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const INVALID_ARGUMENT: i32 = -1;
const TIMEOUT: i32 = -4;
const DISCONNECTED: i32 = -5;
const PACKET_TOO_BIG: i32 = -6;
const BUSY: i32 = -8;
const INTERNAL: i32 = -10;
const MAX_COPY: usize = 16 * 1024 * 1024;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
const MAX_WAITING: usize = 256;

// Mirrors allblue_ohos_request_t. C and Rust both check the ABI in tests.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    struct_size: usize,
    operation: u32,
    timeout_ms: u32,
    handle: u64,
    flags: u32,
    arg0: u32,
    arg1: u32,
    arg2: u32,
    arg3: u64,
    text: *const c_char,
    text_len: usize,
    data: *const u8,
    data_len: usize,
    read_limit: usize,
    uuid: [u8; 16],
}

pub struct Call {
    id: u32,
    request: Request,
    text: Vec<u8>,
    data: Vec<u8>,
}

struct Response {
    status: i32,
    value: i64,
    uuid: Option<[u8; 16]>,
    data: Vec<u8>,
}

type Emit = unsafe extern "C" fn(*mut c_void, i64, *const u8, *const u8, usize);

#[derive(Default)]
struct Relay {
    // The TSFN is owned by the registered runtime. Cleanup clears this under
    // the same lock used for enqueueing, before releasing the base reference.
    tsfn: Option<usize>,
    started: bool,
    serial: u32,
    waiting: BTreeMap<u32, SyncSender<Response>>,
}

fn relay() -> MutexGuard<'static, Relay> {
    static RELAY: OnceLock<Mutex<Relay>> = OnceLock::new();
    RELAY
        .get_or_init(|| Mutex::new(Relay::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Relay {
    fn next_id(&mut self) -> Option<u32> {
        // IDs are never reused: a late ArkTS callback cannot answer a newer
        // request after the original request's worker has returned.
        self.serial = self.serial.checked_add(1)?;
        Some(self.serial)
    }

    fn complete(&mut self, id: u32, response: Response) -> bool {
        self.waiting
            .remove(&id)
            .is_some_and(|sender| sender.try_send(response).is_ok())
    }
}

#[no_mangle]
pub extern "C" fn allblue_napi_start_host(tsfn: *mut c_void) -> i32 {
    if tsfn.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut relay = relay();
    if relay.started {
        return BUSY;
    }
    relay.started = true;
    relay.tsfn = Some(tsfn as usize);
    0
}

#[no_mangle]
pub extern "C" fn allblue_napi_stop_host(tsfn: *mut c_void) -> bool {
    let mut relay = relay();
    if relay.tsfn != Some(tsfn as usize) {
        return false;
    }
    relay.tsfn = None;
    relay.waiting.clear();
    true
}

unsafe fn copy_bytes(input: *const u8, len: usize) -> Result<Vec<u8>, i32> {
    if len == 0 {
        return Ok(Vec::new());
    }
    if input.is_null() {
        return Err(INVALID_ARGUMENT);
    }
    if len > MAX_COPY {
        return Err(PACKET_TOO_BIG);
    }
    let mut copy = Vec::new();
    copy.try_reserve_exact(len).map_err(|_| INTERNAL)?;
    // SAFETY: Each C caller provides readable storage for its reported length.
    copy.extend_from_slice(unsafe { std::slice::from_raw_parts(input, len) });
    Ok(copy)
}

/// # Safety
/// request is readable for its versioned size and its slices are valid for
/// this call. emit and its context remain valid until this function returns.
#[no_mangle]
pub unsafe extern "C" fn allblue_napi_dispatch(
    _context: *mut c_void,
    request: *const Request,
    emit: Option<Emit>,
    emit_context: *mut c_void,
) -> i32 {
    if request.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: The first size_t is the C ABI's versioned prefix.
    if unsafe { request.cast::<usize>().read() } < std::mem::size_of::<Request>() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: The prefix confirms the caller provided a full Request.
    let mut request = unsafe { request.read() };
    if request.handle > MAX_SAFE_INTEGER || request.arg3 > MAX_SAFE_INTEGER {
        return INVALID_ARGUMENT;
    }
    if request.read_limit > MAX_COPY {
        return PACKET_TOO_BIG;
    }
    // SAFETY: The ABI supplies length-delimited readable inputs for this call.
    let text = match unsafe { copy_bytes(request.text.cast(), request.text_len) } {
        Ok(value) if std::str::from_utf8(&value).is_ok() => value,
        Ok(_) => return INVALID_ARGUMENT,
        Err(status) => return status,
    };
    // SAFETY: Same input lifetime as the text slice.
    let data = match unsafe { copy_bytes(request.data, request.data_len) } {
        Ok(value) => value,
        Err(status) => return status,
    };
    // The ArkTS thread owns the device deadline. Allow bounded time for the
    // two thread hops even for no-wait requests.
    let wait = Duration::from_millis(u64::from(request.timeout_ms) + 2_000);
    // Retain only the owned vectors in the queued message.
    request.text = ptr::null();
    request.data = ptr::null();
    let (sender, receiver) = mpsc::sync_channel(1);
    let id;
    {
        let mut relay = relay();
        let Some(tsfn) = relay.tsfn else {
            return DISCONNECTED;
        };
        if relay.waiting.len() >= MAX_WAITING {
            return BUSY;
        }
        let Some(call_id) = relay.next_id() else {
            return INTERNAL;
        };
        id = call_id;
        relay.waiting.insert(id, sender);
        let packed = Box::into_raw(Box::new(Call {
            id,
            request,
            text,
            data,
        }));
        // SAFETY: The registered TSFN is live under the lock. The queue
        // takes ownership of packed only when it accepts the call.
        let status = unsafe { enqueue(tsfn as *mut c_void, packed) };
        if status != 0 {
            relay.waiting.remove(&id);
            if status == DISCONNECTED {
                relay.tsfn = None;
                relay.waiting.clear();
            }
            // SAFETY: Failed enqueue left ownership with this thread.
            drop(unsafe { Box::from_raw(packed) });
            return status;
        }
    }

    let response = match receiver.recv_timeout(wait) {
        Ok(response) => response,
        Err(mpsc::RecvTimeoutError::Disconnected) => return DISCONNECTED,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let mut relay = relay();
            if relay.waiting.remove(&id).is_some() {
                return TIMEOUT;
            }
            // If completion won the lock at the timeout boundary, consume it
            // so that an accepted handle always has a native owner.
            match receiver.try_recv() {
                Ok(response) => response,
                Err(_) => return DISCONNECTED,
            }
        }
    };
    if response.status == 0 && emits_value(request.operation) {
        if let Some(emit) = emit {
            let uuid = response
                .uuid
                .as_ref()
                .map_or(ptr::null(), |uuid| uuid.as_ptr());
            let data = if response.data.is_empty() {
                ptr::null()
            } else {
                response.data.as_ptr()
            };
            // SAFETY: Only this dispatch thread calls emit; all output buffers
            // outlive the callback and are borrowed for that duration.
            unsafe {
                emit(
                    emit_context,
                    response.value,
                    uuid,
                    data,
                    response.data.len(),
                )
            };
        }
    }
    response.status
}

fn emits_value(operation: u32) -> bool {
    // Operations with an OK-only result in allblue_ohos.h. A zero-byte USB
    // input still emits, as do reads and successful numeric zero replies.
    !matches!(operation, 3 | 4 | 22 | 34 | 49 | 51 | 52 | 56 | 82)
}

#[cfg(not(test))]
unsafe fn enqueue(tsfn: *mut c_void, call: *mut Call) -> i32 {
    extern "C" {
        fn allblue_napi_enqueue_host(tsfn: *mut c_void, call: *mut c_void) -> i32;
    }
    // SAFETY: The registered relay owns the TSFN and call is a live Box pointer.
    unsafe { allblue_napi_enqueue_host(tsfn, call.cast()) }
}

#[cfg(test)]
unsafe fn enqueue(tsfn: *mut c_void, call: *mut Call) -> i32 {
    // SAFETY: Tests register a live Sender<usize> as the relay context.
    let sender = unsafe { &*tsfn.cast::<mpsc::Sender<usize>>() };
    if sender.send(call as usize).is_ok() {
        0
    } else {
        BUSY
    }
}

/// # Safety
/// call is an unconsumed queue item. request and id are valid writable output
/// slots. The returned pointers borrow the call until allblue_napi_drop_call.
#[no_mangle]
pub unsafe extern "C" fn allblue_napi_call_parts(
    call: *const Call,
    request: *mut Request,
    id: *mut u32,
) {
    // SAFETY: The queue grants temporary access to this call and its outputs.
    let call = unsafe { &*call };
    let mut output = call.request;
    output.text = call.text.as_ptr().cast();
    output.data = call.data.as_ptr();
    // SAFETY: Both output slots are writable and non-overlapping.
    unsafe {
        request.write(output);
        id.write(call.id);
    }
}

/// # Safety
/// call is the unique owned item from a successful enqueue.
#[no_mangle]
pub unsafe extern "C" fn allblue_napi_drop_call(call: *mut Call) {
    // SAFETY: One TSFN callback consumes each successful enqueue.
    drop(unsafe { Box::from_raw(call) });
}

/// # Safety
/// data and uuid are readable for len and 16 bytes respectively if non-null.
#[no_mangle]
pub unsafe extern "C" fn allblue_napi_complete_host(
    id: u32,
    mut status: i32,
    value: i64,
    uuid: *const u8,
    data: *const u8,
    len: usize,
) -> bool {
    let mut relay = relay();
    if !relay.waiting.contains_key(&id) {
        return false;
    }
    let mut output = Vec::new();
    let mut uuid_output = None;
    if status == 0 {
        // SAFETY: Output remains readable until this callback returns.
        match unsafe { copy_bytes(data, len) } {
            Ok(bytes) => output = bytes,
            Err(error) => status = error,
        }
        if !uuid.is_null() {
            // SAFETY: The marshaler validated the UUID's 16-byte size.
            uuid_output = Some(unsafe { uuid.cast::<[u8; 16]>().read() });
        }
    }
    relay.complete(
        id,
        Response {
            status,
            value,
            uuid: uuid_output,
            data: output,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn request_layout_matches_64_bit_c_abi() {
        assert_eq!(size_of::<Request>(), 104);
        assert_eq!(offset_of!(Request, arg3), 40);
        assert_eq!(offset_of!(Request, text), 48);
        assert_eq!(offset_of!(Request, data), 64);
        assert_eq!(offset_of!(Request, uuid), 88);
    }

    #[test]
    fn cancelled_request_cannot_be_completed_or_match_another_request() {
        let mut relay = Relay::default();
        let (sender, receiver) = mpsc::sync_channel(1);
        let first = relay.next_id().unwrap_or_default();
        relay.waiting.insert(first, sender);
        assert!(relay.waiting.remove(&first).is_some());
        assert!(receiver.try_recv().is_err());
        let next = relay.next_id().unwrap_or_default();
        let (sender, receiver) = mpsc::sync_channel(1);
        relay.waiting.insert(next, sender);
        let reply = || Response {
            status: 0,
            value: 7,
            uuid: None,
            data: vec![0, 0xff],
        };
        assert!(!relay.complete(first, reply()));
        assert!(relay.complete(next, reply()));
        assert!(!relay.complete(next, reply()));
        assert_eq!(
            receiver.try_recv().ok().map(|value| value.data),
            Some(vec![0, 0xff])
        );
    }

    #[test]
    fn dispatch_copies_binary_request_and_emits_on_calling_thread() {
        let (sender, receiver) = mpsc::channel::<usize>();
        let token = (&sender as *const mpsc::Sender<usize>).cast_mut().cast();
        assert_eq!(allblue_napi_start_host(token), 0);
        let runtime = std::thread::spawn(move || {
            let item = receiver.recv().unwrap_or_default() as *mut Call;
            assert!(!item.is_null());
            // SAFETY: The receiver now owns the live queued call.
            unsafe {
                let mut out = std::mem::MaybeUninit::<Request>::uninit();
                let mut id = 0;
                allblue_napi_call_parts(item, out.as_mut_ptr(), &mut id);
                let out = out.assume_init();
                assert_eq!(
                    std::slice::from_raw_parts(out.text.cast::<u8>(), out.text_len),
                    b"a\0b"
                );
                assert_eq!(
                    std::slice::from_raw_parts(out.data, out.data_len),
                    &[0, 0xff]
                );
                assert_eq!(out.uuid, [42; 16]);
                assert_eq!(out.flags, 1);
                allblue_napi_drop_call(item);
                assert!(allblue_napi_complete_host(
                    id,
                    0,
                    123,
                    [7; 16].as_ptr(),
                    [8, 9].as_ptr(),
                    2
                ));
                assert!(!allblue_napi_complete_host(
                    id,
                    0,
                    456,
                    ptr::null(),
                    ptr::null(),
                    0
                ));
            }
        });
        struct Emitted {
            id: std::thread::ThreadId,
            value: i64,
            uuid: [u8; 16],
            bytes: Vec<u8>,
        }
        unsafe extern "C" fn emit(
            context: *mut c_void,
            value: i64,
            uuid: *const u8,
            data: *const u8,
            len: usize,
        ) {
            // SAFETY: The test passes a writable Emitted and dispatch supplies
            // the two borrowed buffers for the callback duration.
            unsafe {
                let emitted = &mut *context.cast::<Emitted>();
                emitted.id = std::thread::current().id();
                emitted.value = value;
                emitted.uuid = uuid.cast::<[u8; 16]>().read();
                emitted.bytes = std::slice::from_raw_parts(data, len).to_vec();
            }
        }
        let mut output = Emitted {
            id: std::thread::current().id(),
            value: 0,
            uuid: [0; 16],
            bytes: vec![],
        };
        let request = Request {
            struct_size: size_of::<Request>(),
            operation: 25,
            timeout_ms: 20,
            handle: 9,
            flags: 1,
            arg0: 0,
            arg1: 0,
            arg2: 0,
            arg3: 0,
            text: b"a\0b".as_ptr().cast(),
            text_len: 3,
            data: [0, 0xff].as_ptr(),
            data_len: 2,
            read_limit: 0,
            uuid: [42; 16],
        };
        // SAFETY: Request and callback context are readable and live throughout dispatch.
        let status = unsafe {
            allblue_napi_dispatch(
                ptr::null_mut(),
                &request,
                Some(emit),
                (&mut output as *mut Emitted).cast(),
            )
        };
        assert!(allblue_napi_stop_host(token));
        assert!(runtime.join().is_ok());
        assert_eq!(status, 0);
        assert_eq!(output.id, std::thread::current().id());
        assert_eq!(output.value, 123);
        assert_eq!(output.uuid, [7; 16]);
        assert_eq!(output.bytes, [8, 9]);
    }

    #[test]
    fn malformed_or_oversized_slices_fail_before_dereference() {
        // SAFETY: The helper rejects these invalid slices before reading them.
        unsafe {
            assert_eq!(copy_bytes(ptr::null(), 1), Err(INVALID_ARGUMENT));
            assert_eq!(
                copy_bytes(ptr::NonNull::<u8>::dangling().as_ptr(), MAX_COPY + 1),
                Err(PACKET_TOO_BIG)
            );
            assert_eq!(copy_bytes(ptr::null(), 0), Ok(vec![]));
        }
    }
}
