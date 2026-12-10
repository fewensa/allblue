use crate::{abi::*, boundary::*};
use std::ptr;

pub struct AccessoryObserver {
    #[cfg(feature = "classic")]
    watch: allblue_classic::accessory::AccessoryWatcher,
    #[cfg(not(feature = "classic"))]
    _unavailable: std::convert::Infallible,
}

fn check_accessory(platform_supported: bool) -> allblue_core::Result<()> {
    if !platform_supported {
        return Err(allblue_core::Error::new(
            allblue_core::ErrorCode::Unsupported,
            format!(
                "Classic accessory operations are not supported on {}.",
                std::env::consts::OS
            ),
        ));
    }
    allblue_sdk::check_transport(allblue_core::Transport::Classic)
}

/// Call off the main thread. A successful picker requires refreshing connected devices.
#[no_mangle]
pub extern "C" fn allblue_classic_show_accessory_picker(timeout_ms: u32) -> allblue_status_t {
    status(|| {
        if timeout_ms == 0 {
            return Err(invalid("Picker timeout must be positive"));
        }
        check_accessory(cfg!(target_os = "ios"))?;
        #[cfg(feature = "classic")]
        return allblue_classic::accessory::show_accessory_picker_with_timeout(
            std::time::Duration::from_millis(u64::from(timeout_ms)),
        );
        #[cfg(not(feature = "classic"))]
        {
            let _ = timeout_ms;
            Err(crate::transport::unavailable_transport(
                allblue_core::Transport::Classic,
            ))
        }
    })
}

/// Register for subsequent ExternalAccessory attachment and removal events.
#[no_mangle]
pub unsafe extern "C" fn allblue_classic_watch_accessories(
    out: *mut *mut AccessoryObserver,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
        }
        check_accessory(cfg!(target_vendor = "apple"))?;
        #[cfg(feature = "classic")]
        {
            let watch = allblue_classic::accessory::watch_accessories()?;
            // SAFETY: validated storage receives a newly-owned observer.
            unsafe { output(out, Box::into_raw(Box::new(AccessoryObserver { watch }))) }
        }
        #[cfg(not(feature = "classic"))]
        Err(crate::transport::unavailable_transport(
            allblue_core::Transport::Classic,
        ))
    })
}

/// Poll (wait=0) or block. Empty or stopped returns a null device. Free a returned
/// device using allblue_devices_free(device, 1). Attached=0 identifies a removal.
#[no_mangle]
pub unsafe extern "C" fn allblue_classic_accessory_next(
    observer: *const AccessoryObserver,
    wait: u8,
    attached: *mut u8,
    device: *mut *mut allblue_device_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies distinct writable outputs and borrows a live observer.
        unsafe {
            output(attached, 0)?;
            output(device, ptr::null_mut())?;
            let observer = handle(observer)?;
            #[cfg(feature = "classic")]
            while let Some(event) = observer.watch.next(wait != 0) {
                if let Ok(item) = allblue_device_t::from_core(event.device) {
                    output(device, crate::device::devices(vec![item]))?;
                    return output(attached, u8::from(event.attached));
                }
            }
            #[cfg(not(feature = "classic"))]
            let _ = (wait, observer);
        }
        Ok(())
    })
}

/// Unregister and wake a reader; the handle remains owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn allblue_classic_accessory_stop(observer: *const AccessoryObserver) {
    #[cfg(feature = "classic")]
    // SAFETY: caller keeps its handle alive throughout stop.
    if let Some(observer) = unsafe { observer.as_ref() } {
        observer.watch.stop();
    }
    #[cfg(not(feature = "classic"))]
    let _ = observer;
}

/// Free once all concurrent calls have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_classic_accessory_free(observer: *mut AccessoryObserver) {
    if !observer.is_null() {
        // SAFETY: caller returns the original handle exactly once after readers finish.
        drop(unsafe { Box::from_raw(observer) });
    }
}
