use crate::abi::*;
use crate::boundary::{error, handle, invalid, output, status, Context};
use crate::device::{buffer, Device};
use crate::pump::{lock, Pending, Pump};
use allblue_hid::{HidErrorCode, HidReport, HidResult};
use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;

impl Device {
    fn register(
        &self,
        deliver: impl FnMut(Option<HidReport>, &crate::pump::Control) + Send + 'static,
        publish: impl FnOnce(u64, &Pump),
    ) -> HidResult<()> {
        let mut state = lock(&self.watches);
        if state.closed {
            return Err(error(HidErrorCode::Disconnected, "HID device closed"));
        }
        state.pumps.retain(|_, pump| !pump.finished());
        let id = state
            .next
            .checked_add(1)
            .ok_or_else(|| error(HidErrorCode::Busy, "Watch IDs exhausted"))?;
        let pump = Pump::spawn(self.core.watch_input_reports(), deliver)?;
        state.next = id;
        state.pumps.insert(id, pump.clone());
        publish(id, &pump);
        pump.start();
        Ok(())
    }
}
/// Register an independent input subscription. Payload storage is borrowed during the callback.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_watch_input_reports(
    dev: *mut allblue_hid_device_t,
    cb: allblue_hid_watch_report_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller supplies a live device and a writable watch ID slot.
        let dev = unsafe {
            output(out_watch_id, 0)?;
            handle(dev)?
        };
        let cb = cb.ok_or_else(|| invalid("Missing report callback"))?;
        let ctx = Context(user_data);
        dev.register(
            move |item, _| {
                if let Some(report) = item {
                    cb(
                        report.report_id,
                        report.payload.as_ptr(),
                        report.payload.len(),
                        ctx.ptr(),
                    );
                }
            },
            |id, _| {
                // SAFETY: the output slot was validated and is written before the first callback.
                unsafe {
                    out_watch_id.write(id);
                }
            },
        )
    })
}
/// External unwatch waits for the callback to finish. Self-unwatch permits its stack to return.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_unwatch(
    dev: *mut allblue_hid_device_t,
    watch_id: u64,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller holds the device for the call.
        let dev = unsafe { handle(dev)? };
        let (pump, reentrant) = {
            let state = lock(&dev.watches);
            let pump = state
                .pumps
                .get(&watch_id)
                .cloned()
                .ok_or_else(|| error(HidErrorCode::NotFound, "Unknown report watch"))?;
            (pump, state.pumps.values().any(Pump::is_current))
        };
        pump.disable();
        if !reentrant {
            pump.drain();
            lock(&dev.watches).pumps.remove(&watch_id);
        }
        Ok(())
    })
}

pub struct ReportQueue {
    pump: Pump,
    pending: Arc<Pending<HidReport>>,
}
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_watcher_open(
    dev: *mut allblue_hid_device_t,
    queue_capacity: usize,
    on_readable: allblue_hid_doorbell_fn,
    user_data: *mut c_void,
    out: *mut *mut allblue_hid_watcher_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller supplies a live device and a writable handle slot.
        let dev = unsafe {
            output(out, ptr::null_mut())?;
            handle(dev)?
        };
        let pending = Pending::new(queue_capacity);
        let sink = pending.clone();
        let ctx = Context(user_data);
        dev.register(
            move |item, _| {
                sink.push(item);
                if let Some(bell) = on_readable {
                    bell(ctx.ptr());
                }
            },
            |_, pump| {
                let watcher = Box::new(ReportQueue {
                    pending,
                    pump: pump.clone(),
                });
                // SAFETY: publish ownership to the validated slot before enabling the callback.
                unsafe {
                    out.write(Box::into_raw(watcher));
                }
            },
        )
    })
}
/// Returns TIMEOUT when empty. A zero-byte report succeeds and still returns its ID.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_watcher_try_read(
    p: *mut allblue_hid_watcher_t,
    out_report_id: *mut u8,
    buf: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller holds the watcher and supplies distinct writable outputs.
        unsafe {
            output(out_report_id, 0)?;
            output(out_len, 0)?;
            let watcher = handle(p)?;
            let dest = buffer(buf, cap)?;
            if let Some((id, len)) = watcher.pending.take(|report| {
                let n = report.payload.len();
                let dst = dest
                    .get_mut(..n)
                    .ok_or_else(|| error(HidErrorCode::PacketTooBig, "Input buffer too small"))?;
                dst.copy_from_slice(&report.payload);
                Ok((report.report_id, n))
            })? {
                output(out_report_id, id)?;
                output(out_len, len)
            } else if watcher.pump.finished() {
                Err(error(HidErrorCode::Disconnected, "HID watcher closed"))
            } else {
                Err(error(HidErrorCode::Timeout, "No input report available"))
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_watcher_close(p: *mut allblue_hid_watcher_t) {
    status(|| {
        if !p.is_null() {
            // SAFETY: caller releases the live allocation once, after other handle calls.
            let watcher = unsafe { Box::from_raw(p) };
            watcher.pump.stop();
        }
        Ok(())
    });
}
