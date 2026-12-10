use crate::{
    abi::*,
    boundary::{guard, handle, output, status},
};
use std::ptr;

pub struct UsbHotplugHandle {
    #[cfg(feature = "usb")]
    watcher: allblue_usb::UsbHotplugWatcher,
}

#[no_mangle]
pub unsafe extern "C" fn allblue_usb_watch_hotplug(
    out: *mut *mut allblue_usb_hotplug_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
        }
        if !cfg!(target_os = "android") {
            return Err(allblue_core::Error::new(
                allblue_core::ErrorCode::Unsupported,
                format!(
                    "Android USB hotplug is not supported on {}.",
                    std::env::consts::OS
                ),
            ));
        }
        allblue_sdk::check_transport(allblue_core::Transport::Usb)?;
        #[cfg(feature = "usb")]
        {
            let watcher = allblue_usb::watch_hotplug()?;
            // SAFETY: the output was validated above; the handle is owned until close.
            unsafe { output(out, Box::into_raw(Box::new(UsbHotplugHandle { watcher }))) }
        }
        #[cfg(not(feature = "usb"))]
        Err(crate::transport::unavailable_transport(
            allblue_core::Transport::Usb,
        ))
    })
}

/// A timeout returns success and a NULL device; release a returned device with allblue_devices_free(device, 1).
/// Kind is 1 for attached, 2 for permission granted, 3 for detached.
#[no_mangle]
pub unsafe extern "C" fn allblue_usb_hotplug_next(
    watcher: *const allblue_usb_hotplug_t,
    timeout_ms: u32,
    kind: *mut i32,
    device: *mut *mut allblue_device_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: a live watcher and distinct writable outputs are required.
        unsafe {
            output(device, ptr::null_mut())?;
            output(kind, 0)?;
            let w = handle(watcher)?;
            #[cfg(feature = "usb")]
            {
                let timeout = std::time::Duration::from_millis(timeout_ms.into());
                let started = std::time::Instant::now();
                while let Some(event) = w
                    .watcher
                    .next_timeout(timeout.saturating_sub(started.elapsed()))?
                {
                    if let Ok(item) = allblue_device_t::from_core(event.device) {
                        output(device, crate::device::devices(vec![item]))?;
                        return output(kind, event.kind as i32);
                    }
                }
            }
            #[cfg(not(feature = "usb"))]
            let _ = (w, timeout_ms);
        }
        Ok(())
    })
}

/// Release the watcher after all next calls have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_usb_hotplug_close(watcher: *mut allblue_usb_hotplug_t) {
    if !watcher.is_null() {
        guard((), || {
            // SAFETY: caller returns the handle once after its last use.
            drop(unsafe { Box::from_raw(watcher) });
            Ok(())
        });
    }
}
