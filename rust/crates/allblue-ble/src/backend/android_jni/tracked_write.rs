use super::state::decode_error_code;
use crate::{Uuid, WritePropertyMode};
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::jni_ext::{sys::jvalue, Env, JavaVmSlot, Reply, Return};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

static VM: JavaVmSlot = JavaVmSlot::new();
static AVAILABLE: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
const PENDING: i32 = i32::MIN;
const ANDROID_WRITE_BUSY: i32 = 201;

pub(super) fn register(env: &Env) {
    if VM
        .install(
            env,
            c"io/allblue/android/BleGattTrackedWrite",
            &[
                (c"submit", c"(JJLjava/lang/String;Ljava/lang/String;Z[B)I"),
                (c"await", c"(JJ)I"),
                (c"release", c"(JJ)V"),
            ],
        )
        .is_ok()
    {
        AVAILABLE.store(true, Ordering::Release);
    }
}

pub(super) fn available() -> bool {
    AVAILABLE.load(Ordering::Acquire)
}

fn status(reply: Reply) -> Result<i32> {
    match reply {
        Reply::Int(code) => Ok(code),
        _ => Err(Error::new(
            ErrorCode::Internal,
            "Invalid Android write status",
        )),
    }
}

fn failed(code: i32) -> Error {
    let kind = if code < 0 {
        decode_error_code(code)
    } else if code == ANDROID_WRITE_BUSY {
        ErrorCode::Busy
    } else {
        ErrorCode::Io
    };
    Error::new(kind, format!("Android GATT write status {code}")).with_os_error(code)
}

pub(super) fn write(
    handle: u64,
    service: Uuid,
    characteristic: Uuid,
    property: WritePropertyMode,
    packet: &[u8],
    check: impl Fn() -> Result<()>,
    submitted: &(dyn Fn() + Sync),
) -> Result<usize> {
    let io = |e: allblue_pal::PalError| Error::new(ErrorCode::Io, e.to_string());
    let env = VM.attach().map_err(io)?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let ids = [jvalue { j: handle as i64 }, jvalue { j: id as i64 }];
    let args = [
        ids[0],
        ids[1],
        env.string_arg(&service.to_string()).map_err(io)?,
        env.string_arg(&characteristic.to_string()).map_err(io)?,
        jvalue {
            z: property == WritePropertyMode::WithResponse,
        },
        env.bytes_arg(packet).map_err(io)?,
    ];
    let mut retries = 0;
    loop {
        check()?;
        // SAFETY: index 0 is submit(JJLjava/lang/String;Ljava/lang/String;Z[B)I.
        let code = status(unsafe { env.invoke(0, &args, Return::Int) }.map_err(io)?)?;
        match code {
            0 => break,
            PENDING => (),
            ANDROID_WRITE_BUSY if retries < 8 => retries += 1,
            other => return Err(failed(other)),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // This guard releases the caller's result slot even on cancellation or unwind.
    struct Release<'a>(&'a allblue_pal::jni_ext::AttachGuard<'a>, [jvalue; 2]);
    impl Drop for Release<'_> {
        fn drop(&mut self) {
            // SAFETY: index 2 is release(JJ)V on this thread's attached frame.
            let _ = unsafe { self.0.invoke(2, &self.1, Return::Void) };
        }
    }
    let _release = Release(&env, ids);
    submitted();
    loop {
        check().map_err(Error::with_delivery_unknown)?;
        // SAFETY: index 1 is await(JJ)I and bounds each wait to observe the cutoff.
        let reply = unsafe { env.invoke(1, &ids, Return::Int) }
            .map_err(|e| io(e).with_delivery_unknown())?;
        match status(reply).map_err(Error::with_delivery_unknown)? {
            PENDING => continue,
            0 => return Ok(packet.len()),
            code => return Err(failed(code).with_delivery_unknown()),
        }
    }
}
