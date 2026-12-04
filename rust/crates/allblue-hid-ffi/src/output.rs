use crate::{
    abi::*,
    boundary::{handle, invalid, output, status, Context},
    device::data,
    pump::lock,
};
use allblue_hid::{HidErrorCode, HidPreparedWrite};
use std::ffi::c_void;
use std::sync::Mutex;

pub struct PreparedHidWrite(Mutex<Option<HidPreparedWrite>>);

/// Admit one output report at API entry. The ticket pins its device and can be
/// discarded without sending a report. It may be executed only once.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_prepare_output_write(
    dev: *const allblue_hid_device_t,
    out: *mut *mut allblue_hid_prepared_write_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides a live device and a separate writable ticket slot.
        unsafe {
            output(out, std::ptr::null_mut())?;
            let ticket = handle(dev)?.core.prepare_output_write();
            output(
                out,
                Box::into_raw(Box::new(PreparedHidWrite(Mutex::new(Some(ticket))))),
            )
        }
    })
}

/// Send one discrete output report. All counts exclude the report ID and
/// platform padding. A valid call returns OK with the operation status in out.
/// The optional submission callback is borrowed only until this function returns.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_prepared_output_write_report(
    ticket: *const allblue_hid_prepared_write_t,
    report_id: u8,
    payload: *const u8,
    len: usize,
    on_submitted: allblue_hid_submitted_fn,
    ctx: *mut c_void,
    out: *mut allblue_hid_write_report_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller retains all input storage, callback context and the ticket;
        // the size-prefixed result is distinct writable storage.
        unsafe {
            let size = size_of::<allblue_hid_write_report_t>() as u32;
            if out.is_null() || out.cast::<u32>().read() < size {
                return Err(invalid("HID write report is too small"));
            }
            let bytes = data(payload, len)?;
            let prepared = lock(&handle(ticket)?.0)
                .take()
                .ok_or_else(|| invalid("HID write ticket already executed"))?;
            let context = Context(ctx);
            let invoke = || {
                if let Some(cb) = on_submitted {
                    cb(context.ptr());
                }
            };
            let report = prepared.execute(report_id, bytes, Some(&invoke));
            let code = status(|| report.error.map_or(Ok(()), Err));
            output(
                out,
                allblue_hid_write_report_t {
                    struct_size: size,
                    status: code,
                    outcome: match code {
                        0 => 0,
                        n if n == HidErrorCode::Cancelled as i32 => 2,
                        _ => 1,
                    },
                    confirmation: report.confirmation as i32,
                    confirmed_bytes: report.confirmed_bytes,
                    submitted_unknown_bytes: report.submitted_unknown_bytes.unwrap_or(usize::MAX),
                    unsubmitted_bytes: report.unsubmitted_bytes,
                    observes_submission: report.observes_submission.into(),
                },
            )
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_prepared_write_free(
    ticket: *mut allblue_hid_prepared_write_t,
) {
    if !ticket.is_null() {
        let _ = status(|| {
            // SAFETY: caller releases the owned ticket once after all uses end.
            drop(unsafe { Box::from_raw(ticket) });
            Ok(())
        });
    }
}

/// Cancel admitted output writes. Later tickets and input/feature reports remain independent.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_cancel_writes(
    dev: *const allblue_hid_device_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller borrows a live device for this operation.
        unsafe { handle(dev)? }.core.cancel_writes();
        Ok(())
    })
}
