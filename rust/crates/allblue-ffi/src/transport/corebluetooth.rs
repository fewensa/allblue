use super::*;
use std::ffi::c_void;
use std::ptr;

#[allow(non_camel_case_types)]
pub type allblue_corebluetooth_discover_fn =
    Option<extern "C" fn(*const allblue_device_t, *mut c_void, *mut c_void, *mut c_void)>;

/// Run discovery on a caller-supplied serial dispatch queue. The callback borrows
/// its device, CBPeripheral and advertisement NSDictionary until it returns.
/// Retain native objects before storing them. Keep context live until
/// allblue_discover_stop returns. Start and stop off the callback queue.
#[no_mangle]
pub unsafe extern "C" fn allblue_corebluetooth_discover(
    queue: *mut c_void,
    callback: allblue_corebluetooth_discover_fn,
    context: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: start a private scan on the supplied queue.
    unsafe {
        allblue_corebluetooth_discover_filtered(queue, ptr::null_mut(), callback, context, out)
    }
}
/// services is an optional NSArray<CBUUID *> borrowed through this call.
#[no_mangle]
pub unsafe extern "C" fn allblue_corebluetooth_discover_filtered(
    queue: *mut c_void,
    services: *mut c_void,
    callback: allblue_corebluetooth_discover_fn,
    context: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: the caller keeps the service filter and optional queue live for startup.
    unsafe {
        allblue_corebluetooth_discover_with_manager(
            queue,
            ptr::null_mut(),
            services,
            callback,
            context,
            out,
        )
    }
}
/// Share a manager on its actual delegate queue. An existing scan continues after stop.
#[no_mangle]
pub unsafe extern "C" fn allblue_corebluetooth_discover_with_manager(
    queue: *mut c_void,
    manager: *mut c_void,
    services: *mut c_void,
    callback: allblue_corebluetooth_discover_fn,
    context: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides distinct writable output and a live serial queue.
        unsafe {
            output(out, ptr::null_mut())?;
            #[cfg(feature = "ble")]
            {
                use crate::{boundary::Context, callback::Callbacks, discovery::Discoverer};
                let callback = callback.ok_or_else(|| invalid("Missing device callback"))?;
                let context = Context(context);
                let calls = Arc::new(Callbacks::default());
                let active = calls.clone();
                let backend = allblue_ble::backend::apple_cb::scan_shared(
                    queue,
                    manager,
                    services,
                    Arc::new(move |ad, peripheral, dict| {
                        if let Some(_call) = active.enter() {
                            if let Ok(device) = allblue_device_t::from_core(ad.into()) {
                                callback(&device, peripheral, dict, context.ptr());
                            }
                        }
                    }),
                )?;
                output(
                    out,
                    Box::into_raw(Box::new(Discoverer {
                        calls,
                        backend,
                        #[cfg(feature = "net")]
                        udp_match: None,
                    })),
                )
            }
            #[cfg(not(feature = "ble"))]
            {
                let _ = (queue, manager, services, callback, context);
                Err(unavailable_transport(Transport::Ble))
            }
        }
    })
}

/// Adopt a powered-on manager and its peripheral on the manager's actual serial queue.
/// Existing delegates receive forwarded callbacks and an existing connection is preserved.
/// Call open, channel operations and close/free from outside the delegate queue.
#[no_mangle]
pub unsafe extern "C" fn allblue_corebluetooth_open(
    queue: *mut c_void,
    manager: *mut c_void,
    peripheral: *mut c_void,
    opts: *const allblue_ble_open_opts_t,
    out: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies readable versioned options and live CoreBluetooth objects.
        unsafe {
            output(out, ptr::null_mut())?;
            #[cfg(feature = "ble")]
            {
                let mut opts = versioned(opts)?;
                opts.device_id = c"native".as_ptr();
                let (endpoint, parsers) = super::ble::endpoint(opts)?;
                let core = allblue_ble::backend::apple_cb::open_native(
                    queue, manager, peripheral, endpoint,
                )?;
                output(
                    out,
                    Box::into_raw(Box::new(ChannelHandle { core, parsers })),
                )
            }
            #[cfg(not(feature = "ble"))]
            {
                let _ = (queue, manager, peripheral, opts);
                Err(unavailable_transport(Transport::Ble))
            }
        }
    })
}

/// Borrow the channel's CBCentralManager and CBPeripheral. Keep the channel open
/// during use and synchronize against close. Call from outside the delegate queue.
/// Leave delegate and connection management to the channel.
#[no_mangle]
pub unsafe extern "C" fn allblue_corebluetooth_handles(
    channel: *const allblue_channel_t,
    manager: *mut *mut c_void,
    peripheral: *mut *mut c_void,
) -> allblue_status_t {
    status(|| {
        // SAFETY: both outputs are distinct writable slots, and channel remains open.
        unsafe {
            output(manager, ptr::null_mut())?;
            output(peripheral, ptr::null_mut())?;
            #[cfg(feature = "ble")]
            {
                let driver = crate::boundary::handle(channel)?
                    .core
                    .driver_as::<allblue_ble::BleChannelDriver>()
                    .ok_or_else(|| {
                        Error::new(
                            ErrorCode::Unsupported,
                            "Channel has no CoreBluetooth handles",
                        )
                    })?;
                let (m, p) = driver.corebluetooth_handles()?;
                output(manager, m)?;
                output(peripheral, p)
            }
            #[cfg(not(feature = "ble"))]
            {
                let _ = channel;
                Err(unavailable_transport(Transport::Ble))
            }
        }
    })
}
