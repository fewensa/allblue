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
            let info = match result {
                Ok(info) => info,
                Err(error) => {
                    *crate::pump::lock(&errors) = Some(error);
                    return;
                }
            };
            let Ok(item) = allblue_hid_info_t::owned(info) else {
                return;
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
            let pending = &handle(p)?.pending;
            while let Some(info) = pending.take(Clone::clone)? {
                if let Ok(item) = allblue_hid_info_t::owned(info) {
                    return output(out, list(vec![item]));
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::task::Poll;

    struct Idle;
    impl futures_core::Stream for Idle {
        type Item = ();
        fn poll_next(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> Poll<Option<Self::Item>> {
            Poll::Pending
        }
    }

    #[test]
    fn watcher_skips_invalid_paths_and_preserves_descriptor_text() -> HidResult<()> {
        let pending = Pending::new(8);
        pending.push(Some(Ok(ALLBlueHidInfo {
            id: "invalid".into(),
            path: "/dev/hidraw0\0suffix".into(),
            ..Default::default()
        })));
        pending.push(Some(Ok(ALLBlueHidInfo {
            id: "intact".into(),
            path: "/dev/hidraw1".into(),
            manufacturer: Some("Manufacturer\0\0".into()),
            product: Some("\0\0".into()),
            serial_number: Some("Serial\0suffix".into()),
            ..Default::default()
        })));
        let pump = Pump::spawn(Idle, |_, _| {})?;
        let handle = Box::into_raw(Box::new(DeviceQueue { pending, pump }));
        let mut info = ptr::null_mut();
        // SAFETY: the handle and view are owned by this test, and each is freed once.
        unsafe {
            assert_eq!(allblue_hid_discover_watcher_try_next(handle, &mut info), 0);
            assert!(!info.is_null());
            assert_eq!(CStr::from_ptr((*info).id).to_bytes(), b"intact");
            assert_eq!(
                CStr::from_ptr((*info).manufacturer).to_bytes(),
                b"Manufacturer"
            );
            assert_eq!(CStr::from_ptr((*info).serial_number).to_bytes(), b"Serial");
            assert!((*info).product.is_null());
            crate::info::allblue_hid_devices_free(info, 1);
            assert_eq!(allblue_hid_discover_watcher_try_next(handle, &mut info), 0);
            assert!(info.is_null());
            allblue_hid_discover_watcher_close(handle);
        }
        Ok(())
    }
}
