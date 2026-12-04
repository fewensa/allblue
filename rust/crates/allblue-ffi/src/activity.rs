use crate::abi::allblue_status_t;
use crate::{boundary::*, transport::selector};
use allblue_core::{DiscoveryStateWatcher, Result, Transport};
use std::ptr;

const CAPABILITIES: allblue_core::DiscoveryCapabilities = allblue_core::DiscoveryCapabilities {
    ble: cfg!(feature = "ble"),
    classic: cfg!(feature = "classic"),
    usb: cfg!(feature = "usb"),
    serial: cfg!(feature = "serial"),
    net: cfg!(feature = "net"),
};

fn checked(value: i32) -> Result<Transport> {
    let kind = selector(value)?;
    CAPABILITIES.check(kind)?;
    Ok(kind)
}

pub struct ActivityWatcher(DiscoveryStateWatcher);
#[allow(non_camel_case_types)]
pub type allblue_discovery_state_watcher_t = ActivityWatcher;

#[no_mangle]
pub unsafe extern "C" fn allblue_is_discovering(transport: i32, out: *mut u8) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller provides a writable byte.
        unsafe { output(out, allblue_core::is_discovering(checked(transport)?) as u8) }
    })
}

/// The first read yields the current state. Later reads return each transition.
#[no_mangle]
pub unsafe extern "C" fn allblue_watch_discovery_state(
    transport: i32,
    out: *mut *mut allblue_discovery_state_watcher_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller provides writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
        }
        let watch = DiscoveryStateWatcher::open(checked(transport)?);
        // SAFETY: output was validated above; the caller owns the returned handle.
        unsafe { output(out, Box::into_raw(Box::new(ActivityWatcher(watch)))) }
    })
}

/// Set wait to zero to poll. Returns -1 in out_state if closed or no state is ready.
#[no_mangle]
pub unsafe extern "C" fn allblue_discovery_state_next(
    watcher: *const allblue_discovery_state_watcher_t,
    wait: u8,
    out_state: *mut i32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller keeps the watcher live and supplies writable output storage.
        unsafe {
            output(out_state, -1)?;
            let watcher = &handle(watcher)?.0;
            let value = if wait != 0 {
                watcher.wait_next()
            } else {
                watcher.try_next()
            };
            output(out_state, value.map_or(-1, i32::from))
        }
    })
}

/// Stop observation and wake any concurrent reader.
#[no_mangle]
pub unsafe extern "C" fn allblue_discovery_state_stop(
    watcher: *const allblue_discovery_state_watcher_t,
) {
    if !watcher.is_null() {
        guard((), || {
            // SAFETY: the caller keeps the watcher live throughout stop.
            unsafe { handle(watcher)? }.0.close();
            Ok(())
        });
    }
}

/// Free once, after all readers and stop calls have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_discovery_state_free(
    watcher: *mut allblue_discovery_state_watcher_t,
) {
    if !watcher.is_null() {
        // SAFETY: ownership of the original allocation is returned exactly once.
        drop(unsafe { Box::from_raw(watcher) });
    }
}
