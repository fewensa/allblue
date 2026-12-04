use crate::abi::*;
use crate::boundary::{error, handle, invalid, output, status, Context};
use crate::device::{data, Device};
use crate::pump::lock;
use allblue_hid::{ALLBlueHidDevice, HidErrorCode, HidInputSink, HidResult, HidTransport};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};

pub struct InputSink(HidInputSink);
type Write = extern "C" fn(*mut c_void, u8, *const u8, usize, *mut usize) -> i32;
type SendFeature = extern "C" fn(*mut c_void, u8, *const u8, usize) -> i32;
type GetFeature = extern "C" fn(*mut c_void, u8, *mut u8, usize, *mut usize) -> i32;

#[derive(Default)]
struct Activity {
    closed: bool,
    threads: HashMap<ThreadId, usize>,
}
pub(crate) struct Driver {
    ctx: Context,
    write: Write,
    send: Option<SendFeature>,
    get: Option<GetFeature>,
    destroy: Option<extern "C" fn(*mut c_void)>,
    activity: Mutex<Activity>,
    idle: Condvar,
}
impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(f) = self.destroy {
            f(self.ctx.ptr());
        }
    }
}
impl Driver {
    pub fn stop(&self) {
        let mut state = lock(&self.activity);
        state.closed = true;
        if !state.threads.contains_key(&thread::current().id()) {
            drop(
                self.idle
                    .wait_while(state, |s| !s.threads.is_empty())
                    .unwrap_or_else(|e| e.into_inner()),
            );
        }
    }
    fn call<T>(&self, f: impl FnOnce() -> HidResult<T>) -> HidResult<T> {
        let id = thread::current().id();
        {
            let mut state = lock(&self.activity);
            if state.closed {
                return Err(error(
                    HidErrorCode::Disconnected,
                    "Custom HID driver closed",
                ));
            }
            *state.threads.entry(id).or_default() += 1;
        }
        let result = f();
        let mut state = lock(&self.activity);
        if let Some(depth) = state.threads.get_mut(&id) {
            *depth -= 1;
            if *depth == 0 {
                state.threads.remove(&id);
            }
        }
        self.idle.notify_all();
        result
    }
}
fn returned(code: i32) -> HidResult<()> {
    let code = match code {
        0 => return Ok(()),
        -1 => HidErrorCode::InvalidArg,
        -2 => HidErrorCode::NotFound,
        -3 => HidErrorCode::Permission,
        -4 => HidErrorCode::Timeout,
        -5 => HidErrorCode::Disconnected,
        -6 => HidErrorCode::PacketTooBig,
        -7 => HidErrorCode::Unsupported,
        -8 => HidErrorCode::Busy,
        -9 => HidErrorCode::Io,
        -11 => HidErrorCode::Cancelled,
        _ => HidErrorCode::Internal,
    };
    Err(error(code, "Custom HID driver returned an error"))
}
fn count(n: usize, capacity: usize) -> HidResult<usize> {
    if n > capacity {
        Err(invalid("Custom HID driver returned an invalid length"))
    } else {
        Ok(n)
    }
}
impl HidTransport for Driver {
    fn output(&self, id: u8, bytes: &[u8]) -> HidResult<usize> {
        self.call(|| {
            let mut n = 0;
            returned((self.write)(
                self.ctx.ptr(),
                id,
                bytes.as_ptr(),
                bytes.len(),
                &mut n,
            ))?;
            count(n, bytes.len())
        })
    }
    fn output_tracked(
        &self,
        id: u8,
        bytes: &[u8],
        op: &mut allblue_hid::HidOutputControl<'_>,
    ) -> HidResult<usize> {
        self.call(|| {
            let mut n = 0;
            op.attempting()?;
            let status = (self.write)(self.ctx.ptr(), id, bytes.as_ptr(), bytes.len(), &mut n);
            let accepted = count(n, bytes.len())?;
            op.confirm_prefix(accepted);
            returned(status)?;
            Ok(accepted)
        })
    }
    fn send_feature(&self, id: u8, bytes: &[u8]) -> HidResult<()> {
        self.call(|| {
            let f = self
                .send
                .ok_or_else(|| error(HidErrorCode::Unsupported, "No feature writer"))?;
            returned(f(self.ctx.ptr(), id, bytes.as_ptr(), bytes.len()))
        })
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        self.call(|| {
            let f = self
                .get
                .ok_or_else(|| error(HidErrorCode::Unsupported, "No feature reader"))?;
            let mut n = 0;
            returned(f(self.ctx.ptr(), id, buf.as_mut_ptr(), buf.len(), &mut n))?;
            count(n, buf.len())
        })
    }
}

/// Open a custom driver. bind and write_output are required. Feature methods are optional.
/// External close drains active driver calls. destroy runs once after free.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_open_custom(
    vtable: *const allblue_hid_custom_vtable_t,
    out_dev: *mut *mut allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe {
            output(out_dev, ptr::null_mut())?;
        }
        if vtable.is_null() {
            return Err(invalid("Missing HID vtable"));
        }
        // SAFETY: every version begins with a readable u32, including undersized versions.
        if (unsafe { vtable.cast::<u32>().read() } as usize)
            < size_of::<allblue_hid_custom_vtable_t>()
        {
            return Err(invalid("Undersized HID vtable"));
        }
        // SAFETY: the whole v1 prefix is initialized; ignore extensions beyond that prefix.
        let table = unsafe { vtable.read() };
        let bind = table
            .bind
            .ok_or_else(|| invalid("Missing input sink binding"))?;
        let driver = Arc::new(Driver {
            ctx: Context(table.user_data),
            write: table
                .write_output
                .ok_or_else(|| invalid("Missing output writer"))?,
            send: table.send_feature,
            get: table.get_feature,
            destroy: table.destroy,
            activity: Mutex::default(),
            idle: Condvar::new(),
        });
        let (core, sink) = ALLBlueHidDevice::open_custom(driver.clone());
        let mut dev = Device::new(core);
        dev.custom = Some(driver);
        bind(table.user_data, Box::into_raw(Box::new(InputSink(sink))));
        // SAFETY: the caller's validated output slot receives sole ownership of the handle.
        unsafe { output(out_dev, Box::into_raw(dev)) }
    })
}

/// Copy one input report into the independent read and watcher queues.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_input_sink_push(
    sink: *mut allblue_hid_input_sink_t,
    report_id: u8,
    payload: *const u8,
    len: usize,
) -> allblue_hid_status_t {
    // SAFETY: caller holds the sink and borrows len initialized payload bytes.
    status(|| unsafe { handle(sink)?.0.input(report_id, data(payload, len)?) })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_input_sink_disconnect(
    sink: *mut allblue_hid_input_sink_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller holds the live input sink.
        unsafe { handle(sink)? }.0.disconnect();
        Ok(())
    })
}
/// Release once after all input pushes have finished.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_input_sink_free(sink: *mut allblue_hid_input_sink_t) {
    status(|| {
        if !sink.is_null() {
            // SAFETY: bind transferred this allocation to the caller, which now returns it.
            drop(unsafe { Box::from_raw(sink) });
        }
        Ok(())
    });
}
