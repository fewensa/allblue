use crate::abi::*;
use crate::boundary::{handle, invalid, output, status, Context};
use crate::info::list;
use crate::pump::{Pending, Pump};
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidDeviceWatcher, HidError, HidResult};
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};

pub struct Discovery(Pump, Arc<Mutex<Option<HidError>>>);
pub struct DeviceQueue {
    pump: Pump,
    pending: Arc<Pending<HidResult<ALLBlueHidInfo>>>,
}
fn arrivals() -> HidResult<HidDeviceWatcher> {
    ALLBlueHidDevice::discover(None::<fn(&ALLBlueHidInfo) -> bool>)
}

/// Start live device notifications. Both callbacks borrow the info.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover(
    filter: allblue_hid_filter_fn,
    on_device: allblue_hid_discover_fn,
    user_data: *mut c_void,
    out: *mut *mut allblue_hid_discoverer_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: the caller provides writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
        }
        let notify = on_device.ok_or_else(|| invalid("Missing device callback"))?;
        let ctx = Context(user_data);
        let terminal = Arc::new(Mutex::new(None));
        let errors = terminal.clone();
        let pump = Pump::spawn(arrivals()?.into_results(), move |value, state| {
            let Some(result) = value else {
                return;
            };
            let item = match result.and_then(allblue_hid_info_t::owned) {
                Ok(item) => item,
                Err(error) => {
                    *crate::pump::lock(&errors) = Some(error);
                    return;
                }
            };
            if filter.is_none_or(|f| f(&item, ctx.ptr()) != 0) && !state.stopped() {
                notify(&item, ctx.ptr());
            }
        })?;
        // SAFETY: publish ownership before enabling callbacks, including self-stop.
        unsafe {
            output(
                out,
                Box::into_raw(Box::new(Discovery(pump.clone(), terminal))),
            )?;
        }
        pump.start();
        Ok(())
    })
}

/// Return the terminal provider error, or OK while discovery is healthy.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover_status(
    p: *const allblue_hid_discoverer_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller keeps this discovery handle live during the query.
        let scan = unsafe { handle(p)? };
        crate::pump::lock(&scan.1).clone().map_or(Ok(()), Err)
    })
}

/// Release once. External stop waits for active callbacks to return.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover_stop(p: *mut allblue_hid_discoverer_t) {
    status(|| {
        if !p.is_null() {
            // SAFETY: caller transfers ownership of its live discovery handle.
            let discovery = unsafe { Box::from_raw(p) };
            discovery.0.stop();
        }
        Ok(())
    });
}

/// Doorbell arguments carry no borrowed data. Drain try_next until it returns NULL.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover_watcher_open(
    queue_capacity: usize,
    on_readable: allblue_hid_doorbell_fn,
    user_data: *mut c_void,
    out: *mut *mut allblue_hid_discover_watcher_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: the caller provides writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
        }
        let pending = Pending::new(queue_capacity);
        let sink = pending.clone();
        let ctx = Context(user_data);
        let pump = Pump::spawn(arrivals()?.into_results(), move |item, _| {
            sink.push(item);
            if let Some(bell) = on_readable {
                bell(ctx.ptr());
            }
        })?;
        let watcher = Box::new(DeviceQueue {
            pending,
            pump: pump.clone(),
        });
        // SAFETY: the slot remains live and receives ownership before any callback.
        unsafe {
            output(out, Box::into_raw(watcher))?;
        }
        pump.start();
        Ok(())
    })
}

/// Returns NULL when empty. Release each returned device with devices_free(info, 1).
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover_watcher_try_next(
    p: *mut allblue_hid_discover_watcher_t,
    out: *mut *mut allblue_hid_info_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: the caller supplies a live handle and distinct writable output.
        unsafe {
            output(out, ptr::null_mut())?;
            if let Some(item) = handle(p)?
                .pending
                .take(|d| d.clone().and_then(allblue_hid_info_t::owned))?
            {
                output(out, list(vec![item]))?;
            }
        }
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discover_watcher_close(
    p: *mut allblue_hid_discover_watcher_t,
) {
    status(|| {
        if !p.is_null() {
            // SAFETY: the caller transfers this allocation once after outstanding pull calls.
            let watcher = unsafe { Box::from_raw(p) };
            watcher.pump.stop();
        }
        Ok(())
    });
}
