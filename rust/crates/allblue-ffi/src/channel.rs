use crate::abi::*;
use crate::boundary::*;
use crate::flow::Parsers;
use allblue_core::{Channel, ConnectionState, Result};
use std::time::Duration;

pub struct ChannelHandle {
    pub(crate) core: Channel,
    pub(crate) parsers: Parsers,
}
impl ChannelHandle {
    pub(crate) fn new(core: Channel) -> Self {
        Self {
            core,
            parsers: Parsers::default(),
        }
    }
    fn close(&self) -> Result<()> {
        let result = self.core.close();
        self.parsers.close();
        result
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_channel_set_custom_flow(
    ch: *mut allblue_channel_t,
    flow: *const allblue_custom_flow_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the handle stays live, and a non-null flow has a readable size prefix.
        unsafe {
            let ch = handle(ch)?;
            let config = if flow.is_null() {
                None
            } else {
                Some(versioned(flow)?)
            };
            ch.parsers.replace(&ch.core, config)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_write(
    ch: *mut allblue_channel_t,
    data: *const u8,
    len: usize,
    write_mode: i32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows the live channel and len input bytes through the write.
        unsafe {
            let channel = &handle(ch)?.core;
            let _batch = custom_batch(channel);
            channel.write(input(data, len)?, mode(write_mode)?)
        }
    })
}
fn custom_batch(channel: &allblue_core::Channel) -> Option<allblue_core::CallbackBatch> {
    (channel.driver_as::<crate::custom::Driver>().is_some()
        || channel
            .driver_as::<crate::custom::external::Driver>()
            .is_some())
    .then(allblue_core::CallbackBatch::begin)
}
/// Writes the confirmed prefix length to out_written on success and failure.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_write_report(
    ch: *mut allblue_channel_t,
    data: *const u8,
    len: usize,
    write_mode: i32,
    out_written: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller holds the channel and supplies disjoint input and output storage.
        unsafe {
            output(out_written, 0)?;
            let channel = &handle(ch)?.core;
            let _batch = custom_batch(channel);
            match channel.write_report(input(data, len)?, mode(write_mode)?) {
                Ok(n) => output(out_written, n),
                Err(e) => {
                    output(out_written, e.bytes_written())?;
                    Err(e)
                }
            }
        }
    })
}

/// Initialize out->struct_size before calling. On OK, inspect out->status and outcome,
/// including operational failure or cancellation. Copy any diagnostic on this thread.
/// A submitted callback runs at most once during this call, after full payload submission.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_write_report_v2(
    ch: *mut allblue_channel_t,
    data: *const u8,
    len: usize,
    write_mode: i32,
    submitted: allblue_write_submitted_fn,
    user_data: *mut std::ffi::c_void,
    out: *mut allblue_write_report_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the live channel and disjoint buffers are borrowed for this call.
        unsafe {
            execute_write(
                || Ok(handle(ch)?.core.prepare_write()),
                data,
                len,
                WriteTarget::Channel(mode(write_mode)?),
                submitted,
                user_data,
                out,
            )
        }
    })
}

pub struct PreparedWriteHandle(std::sync::Mutex<Option<allblue_core::PreparedWrite>>);

impl PreparedWriteHandle {
    fn take(&self) -> Result<allblue_core::PreparedWrite> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or_else(|| invalid("Write ticket already executed"))
    }
}

/// Admit a write synchronously before scheduling it on a worker. The caller owns
/// the ticket until allblue_prepared_write_free and may discard it without execution.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_prepare_write(
    ch: *const allblue_channel_t,
    out: *mut *mut allblue_prepared_write_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a live channel and a writable handle slot.
        unsafe {
            output(out, std::ptr::null_mut())?;
            let ticket = handle(ch)?.core.prepare_write();
            output(
                out,
                Box::into_raw(Box::new(PreparedWriteHandle(std::sync::Mutex::new(Some(
                    ticket,
                ))))),
            )
        }
    })
}

/// Execute the admitted write once. The result layout and callback contract match
/// allblue_channel_write_report_v2. Free the ticket after execution.
#[no_mangle]
pub unsafe extern "C" fn allblue_prepared_write_report(
    prepared: *const allblue_prepared_write_t,
    data: *const u8,
    len: usize,
    write_mode: i32,
    submitted: allblue_write_submitted_fn,
    user_data: *mut std::ffi::c_void,
    out: *mut allblue_write_report_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller holds the ticket and keeps the buffers and callback valid through return.
        unsafe {
            execute_write(
                || handle(prepared)?.take(),
                data,
                len,
                WriteTarget::Channel(mode(write_mode)?),
                submitted,
                user_data,
                out,
            )
        }
    })
}

enum WriteTarget {
    Channel(allblue_core::WriteMode),
    #[cfg(feature = "ble")]
    Ble(allblue_ble::BleWriteRequest),
}

/// Execute a prepared channel ticket on a characteristic in the selected BLE service.
/// response is -1 for automatic, 0 for without response, or 1 for with response.
/// Initialize out->struct_size and free the one-use ticket after the call.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_prepared_write_report(
    prepared: *const allblue_prepared_write_t,
    characteristic: *const std::ffi::c_char,
    response: i32,
    write_mode: i32,
    data: *const u8,
    len: usize,
    submitted: allblue_write_submitted_fn,
    user_data: *mut std::ffi::c_void,
    out: *mut allblue_write_report_t,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        // SAFETY: caller retains the ticket, UUID, buffers and callback through return.
        unsafe {
            let req =
                crate::transport::ble_write_request(characteristic, response, mode(write_mode)?)?;
            execute_write(
                || handle(prepared)?.take(),
                data,
                len,
                WriteTarget::Ble(req),
                submitted,
                user_data,
                out,
            )
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = (
                prepared,
                characteristic,
                response,
                write_mode,
                data,
                len,
                submitted,
                user_data,
                out,
            );
            Err(allblue_core::Error::new(
                allblue_core::ErrorCode::Unsupported,
                "BLE backend unavailable",
            ))
        }
    })
}

unsafe fn execute_write(
    admit: impl FnOnce() -> Result<allblue_core::PreparedWrite>,
    data: *const u8,
    len: usize,
    target: WriteTarget,
    submitted: allblue_write_submitted_fn,
    user_data: *mut std::ffi::c_void,
    out: *mut allblue_write_report_t,
) -> Result<()> {
    // SAFETY: caller supplies a readable size prefix and disjoint writable
    // storage. Callback and context stay live until the write returns.
    unsafe {
        let size = size_of::<allblue_write_report_t>() as u32;
        if out.is_null() || out.cast::<u32>().read() < size {
            return Err(invalid("Write report output is too small"));
        }
        let bytes = input(data, len)?;
        let prepared = admit()?;
        let _batch = custom_batch(prepared.channel());
        let ctx = Context(user_data);
        let notify = || {
            if let Some(cb) = submitted {
                cb(ctx.ptr());
            }
        };
        let report = match target {
            WriteTarget::Channel(mode) => prepared.execute(bytes, mode, Some(&notify)),
            #[cfg(feature = "ble")]
            WriteTarget::Ble(request) => allblue_ble::BleChannelDriver::write_prepared(
                prepared,
                bytes,
                request,
                Some(&notify),
            )?,
        };
        let code = status(|| report.error.map_or(Ok(()), Err));
        output(
            out,
            allblue_write_report_t {
                struct_size: size,
                outcome: report.outcome as i32,
                confirmation: report.confirmation as i32,
                status: code,
                confirmed_bytes: report.confirmed_bytes,
                submitted_unknown_bytes: report.submitted_unknown_bytes.unwrap_or(usize::MAX),
                unsubmitted_bytes: report.unsubmitted_bytes,
                observes_submission: report.observes_submission.into(),
            },
        )
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_prepared_write_free(ticket: *mut allblue_prepared_write_t) {
    if !ticket.is_null() {
        guard((), || {
            // SAFETY: caller transfers the unique allocation after all uses end.
            drop(unsafe { Box::from_raw(ticket) });
            Ok(())
        });
    }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_cancel_writes(
    ch: *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows the live channel for this call.
        unsafe { handle(ch)? }.core.cancel_writes();
        Ok(())
    })
}

/// Output buffers must be exclusively writable for the call. Only the returned prefix is meaningful.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_read(
    ch: *mut allblue_channel_t,
    buf: *mut u8,
    cap: usize,
    timeout_ms: u32,
    out_read: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a live handle and disjoint output storage.
        unsafe {
            output(out_read, 0)?;
            let n = handle(ch)?.core.read(
                buffer(buf, cap)?,
                Some(Duration::from_millis(timeout_ms.into())),
            )?;
            output(out_read, n)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_read_exact(
    ch: *mut allblue_channel_t,
    buf: *mut u8,
    len: usize,
    timeout_ms: u32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a live handle and an exclusive buffer for len bytes.
        unsafe {
            handle(ch)?
                .core
                .read_exact(buffer(buf, len)?, Duration::from_millis(timeout_ms.into()))
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_try_read(
    ch: *mut allblue_channel_t,
    buf: *mut u8,
    cap: usize,
    out_read: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a live handle and disjoint output storage.
        unsafe {
            output(out_read, 0)?;
            let n = handle(ch)?.core.try_read(buffer(buf, cap)?)?;
            output(out_read, n)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_clear_read_buffer(
    ch: *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller holds a live channel.
        unsafe { handle(ch)? }.core.clear_read_buffer();
        Ok(())
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_state(ch: *const allblue_channel_t) -> i32 {
    guard(ConnectionState::Disconnected as i32, || {
        // SAFETY: a non-null channel stays live for this call.
        Ok(unsafe { handle(ch)? }.core.state() as i32)
    })
}
/// Read the stable kind; use allblue_channel_disconnect_diagnostic for optional diagnostics.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_disconnect_reason(
    ch: *const allblue_channel_t,
    out_kind: *mut i32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller borrows a live handle and a writable output slot.
        unsafe {
            let reason = handle(ch)?.core.disconnect_reason();
            output(out_kind, reason.map_or(0, |r| r.kind as i32))
        }
    })
}
/// Returns the optional backend diagnostic, recording its message for this thread.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_disconnect_diagnostic(
    ch: *const allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows a live handle.
        let reason = unsafe { handle(ch)? }.core.disconnect_reason();
        reason.and_then(|r| r.error).map_or(Ok(()), Err)
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_max_packet_size(ch: *const allblue_channel_t) -> usize {
    // SAFETY: a non-null channel stays live for this call.
    guard(0, || Ok(unsafe { handle(ch)? }.core.max_packet_size()))
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_close(ch: *mut allblue_channel_t) -> allblue_status_t {
    // SAFETY: close borrows the handle and preserves it for subsequent calls.
    status(|| unsafe { handle(ch)? }.close())
}
/// Free once, after concurrent channel operations return. Close may run concurrently with I/O.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_free(ch: *mut allblue_channel_t) {
    if !ch.is_null() {
        guard((), || {
            // SAFETY: caller relinquishes exclusive ownership of the originally returned Box.
            let channel = unsafe { Box::from_raw(ch) };
            channel.close()
        });
    }
}

/// Read one GATT value using UTF-8 UUID strings. On PACKET_TOO_BIG, out_read gives
/// the required capacity. A subsequent call performs a new read.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_read_characteristic(
    ch: *mut allblue_channel_t,
    service_uuid: *const std::ffi::c_char,
    characteristic_uuid: *const std::ffi::c_char,
    buf: *mut u8,
    cap: usize,
    timeout_ms: u32,
    out_read: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a live handle, terminated UUIDs and disjoint output storage.
        unsafe {
            output(out_read, 0)?;
            use allblue_core::{Error, ErrorCode};
            let uuid = |p: *const std::ffi::c_char| {
                if p.is_null() {
                    return Err(invalid("Missing UUID"));
                }
                std::ffi::CStr::from_ptr(p)
                    .to_str()
                    .map_err(|_| invalid("Invalid UUID"))?
                    .parse()
            };
            let driver = crate::ble_capability::channel(ch)?;
            let dest = buffer(buf, cap)?;
            let value = driver.read_characteristic(
                uuid(characteristic_uuid)?,
                if service_uuid.is_null() {
                    None
                } else {
                    Some(uuid(service_uuid)?)
                },
                Duration::from_millis(timeout_ms.into()),
            )?;
            output(out_read, value.len())?;
            dest.get_mut(..value.len())
                .ok_or_else(|| Error::new(ErrorCode::PacketTooBig, "Buffer too small"))?
                .copy_from_slice(&value);
            Ok(())
        }
    })
}

/// Inspect the terminal cause. Returns OK after a graceful close or while open.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_terminal_error(
    ch: *const allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows a live channel.
        unsafe { handle(ch)? }
            .core
            .terminal_error()
            .map_or(Ok(()), Err)
    })
}
