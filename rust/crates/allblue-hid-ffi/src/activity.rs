use crate::{
    abi::allblue_hid_status_t,
    boundary::{handle, output, status},
};
use allblue_hid::{ALLBlueHidDevice, HidDiscoveryStateWatcher};
use std::ptr;

#[allow(non_camel_case_types)]
pub struct allblue_hid_discovery_state_watcher_t(HidDiscoveryStateWatcher);

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_is_discovering(active: *mut u8) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides one writable byte.
        unsafe { output(active, u8::from(ALLBlueHidDevice::is_discovering()?)) }
    })
}

/// The first event is the current state. This observer never starts HID discovery.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_watch_discovery_state(
    out: *mut *mut allblue_hid_discovery_state_watcher_t,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller provides a writable pointer slot.
        unsafe {
            output(out, ptr::null_mut())?;
            let w = ALLBlueHidDevice::watch_discovery_state()?;
            output(
                out,
                Box::into_raw(Box::new(allblue_hid_discovery_state_watcher_t(w))),
            )
        }
    })
}

/// State 0 or 1. Returns -1 in the output when stopped or empty without waiting.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discovery_state_next(
    w: *const allblue_hid_discovery_state_watcher_t,
    wait: u8,
    state: *mut i32,
) -> allblue_hid_status_t {
    status(|| {
        // SAFETY: caller keeps the handle live and supplies writable output through the call.
        unsafe {
            output(state, -1)?;
            output(
                state,
                handle(w)?.0.next_state(wait != 0).map_or(-1, i32::from),
            )
        }
    })
}

/// Wake pending reads before releasing the handle.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discovery_state_stop(
    w: *const allblue_hid_discovery_state_watcher_t,
) {
    status(|| {
        // SAFETY: a non-null handle is live during the call.
        if let Some(w) = unsafe { w.as_ref() } {
            w.0.stop();
        }
        Ok(())
    });
}

/// Free once, after all reads and stops have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_hid_discovery_state_free(
    w: *mut allblue_hid_discovery_state_watcher_t,
) {
    status(|| {
        if !w.is_null() {
            // SAFETY: caller returns the owned handle once.
            drop(unsafe { Box::from_raw(w) });
        }
        Ok(())
    });
}
