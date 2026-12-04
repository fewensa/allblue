use crate::{abi::allblue_status_t, boundary::*, net_abi::allblue_network_binding_t};

/// Opaque owned process-network lease.
pub struct ProcessLease {
    #[cfg(feature = "net")]
    lease: allblue_net::ProcessNetworkBinding,
}

/// On success the caller owns one lease. Release once after concurrent uses finish.
#[no_mangle]
pub unsafe extern "C" fn allblue_process_network_acquire(
    selected: *const allblue_network_binding_t,
    out: *mut *mut ProcessLease,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe { output(out, std::ptr::null_mut()) }?;
        #[cfg(feature = "net")]
        {
            // SAFETY: caller retains selected and its strings during acquisition.
            let binding = unsafe { crate::net::options::binding(selected) }?
                .ok_or_else(|| invalid("Missing selected network"))?;
            let lease = allblue_net::ProcessNetworkBinding::acquire(&binding)?;
            // SAFETY: out was validated above; ownership passes to the caller.
            unsafe { output(out, Box::into_raw(Box::new(ProcessLease { lease }))) }
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = selected;
            Err(crate::net::unavailable())
        }
    })
}

/// Share a confirmed Wi-Fi association and acquire its process-wide route.
#[no_mangle]
pub unsafe extern "C" fn allblue_process_network_acquire_wifi(
    config: *const crate::net_abi::allblue_wifi_config_t,
    interactive: u8,
    out: *mut *mut ProcessLease,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller supplies writable handle storage and borrows config for this call.
        unsafe {
            output(out, std::ptr::null_mut())?;
            let config = versioned(config)?;
            #[cfg(feature = "net")]
            {
                let wifi = crate::wifi::config(config)?;
                let lease =
                    allblue_net::ProcessNetworkBinding::acquire_wifi(wifi, interactive != 0)?;
                output(out, Box::into_raw(Box::new(ProcessLease { lease })))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = (config, interactive);
                Err(crate::net::unavailable())
            }
        }
    })
}

/// Release an owned lease. On success it is consumed; on error it remains owned and can be retried.
/// Null is accepted.
#[no_mangle]
pub unsafe extern "C" fn allblue_process_network_release(
    handle: *mut ProcessLease,
) -> allblue_status_t {
    status(|| {
        if !handle.is_null() {
            #[cfg(feature = "net")]
            // SAFETY: the caller owns this live handle exclusively for release.
            unsafe { &mut *handle }.lease.close()?;
            // SAFETY: release succeeded; the caller transfers the handle exactly once.
            drop(unsafe { Box::from_raw(handle) });
        }
        Ok(())
    })
}

/// Consume an owned handle on destruction, with best-effort route restoration.
/// Use release for an explicit, retryable close. Null is accepted.
#[no_mangle]
pub unsafe extern "C" fn allblue_process_network_free(handle: *mut ProcessLease) {
    if !handle.is_null() {
        // SAFETY: the finalizer transfers sole ownership of a live handle.
        drop(unsafe { Box::from_raw(handle) });
    }
}
