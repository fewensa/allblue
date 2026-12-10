use crate::abi::*;
use crate::boundary::*;
use crate::callback::Callbacks;
use crate::{device, transport};
use allblue_core::{ALLBlueDevice, DeviceWatcher, DiscoveryBackend, DiscoverySink, Error};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[no_mangle]
pub unsafe extern "C" fn allblue_devices(
    transport: i32,
    filter: allblue_device_filter_fn,
    user_data: *mut c_void,
    out_devices: *mut *mut allblue_device_t,
    out_count: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides two distinct writable output slots.
        unsafe {
            output(out_devices, ptr::null_mut())?;
            output(out_count, 0)?;
        }
        let mut result = Vec::new();
        for d in transport::snapshot(transport::selector(transport)?)? {
            let Ok(item) = allblue_device_t::from_core(d) else {
                continue;
            };
            if filter.is_none_or(|f| f(&item, user_data) != 0) {
                result.push(item);
            }
        }
        // SAFETY: both slots were validated before invoking the filter.
        unsafe {
            output(out_count, result.len())?;
            output(out_devices, device::devices(result))
        }
    })
}

struct Receiver {
    ctx: Context,
    filter: allblue_device_filter_fn,
    complete: allblue_doorbell_fn,
    notify: extern "C" fn(*const allblue_device_t, *mut c_void),
    calls: Arc<Callbacks>,
}
impl Receiver {
    fn stop(&self) {
        self.calls.disable();
        if !self.calls.reentrant() {
            self.calls.drain();
        }
    }
}
impl DiscoverySink for Receiver {
    fn complete(&self) {
        if let Some(_call) = self.calls.enter() {
            if let Some(callback) = self.complete {
                callback(self.ctx.ptr());
            }
        }
        self.stop();
    }
    fn push_device(&self, device: ALLBlueDevice) {
        let Ok(device) = allblue_device_t::from_core(device) else {
            return;
        };
        if let Some(f) = self.filter {
            let Some(_call) = self.calls.enter() else {
                return;
            };
            if f(&device, self.ctx.ptr()) == 0 {
                return;
            }
        }
        if let Some(_call) = self.calls.enter() {
            (self.notify)(&device, self.ctx.ptr());
        }
    }
    fn report_error(&self, _: Error) {
        self.stop();
    }
}

pub struct Discoverer {
    #[cfg(feature = "net")]
    pub(crate) udp_match: Option<allblue_net::UdpMatch>,
    pub(crate) calls: Arc<Callbacks>,
    pub(crate) backend: Box<dyn DiscoveryBackend>,
}
#[no_mangle]
pub unsafe extern "C" fn allblue_discover(
    transport: i32,
    filter: allblue_device_filter_fn,
    on_device: allblue_discover_fn,
    user_data: *mut c_void,
    out_discoverer: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: forward the same borrowed callback context and output storage.
    unsafe {
        discover(
            transport,
            false,
            None,
            None,
            filter,
            on_device,
            user_data,
            out_discoverer,
        )
    }
}
/// Start discovery with optional user-initiated access preparation.
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_with_options(
    transport: i32,
    interactive: u8,
    filter: allblue_device_filter_fn,
    on_device: allblue_discover_fn,
    user_data: *mut c_void,
    out_discoverer: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: the owner retains callbacks and user_data until discovery stops.
    unsafe {
        discover(
            transport,
            interactive != 0,
            None,
            None,
            filter,
            on_device,
            user_data,
            out_discoverer,
        )
    }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_classic(
    include_cached: u8,
    complete: allblue_doorbell_fn,
    filter: allblue_device_filter_fn,
    on_device: allblue_discover_fn,
    user_data: *mut c_void,
    out_discoverer: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: forward the same borrowed callback context and output storage.
    unsafe {
        discover(
            2,
            false,
            Some(include_cached != 0),
            complete,
            filter,
            on_device,
            user_data,
            out_discoverer,
        )
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn discover(
    transport: i32,
    interactive: bool,
    cached: Option<bool>,
    complete: allblue_doorbell_fn,
    filter: allblue_device_filter_fn,
    on_device: allblue_discover_fn,
    user_data: *mut c_void,
    out_discoverer: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe {
            output(out_discoverer, ptr::null_mut())?;
        }
        let receiver = Arc::new(Receiver {
            ctx: Context(user_data),
            filter,
            complete,
            notify: on_device.ok_or_else(|| invalid("Missing device callback"))?,
            calls: Arc::default(),
        });
        let backend = match cached {
            Some(cached) => {
                let request =
                    allblue_sdk::AccessRequest::discover(allblue_core::Transport::Classic);
                allblue_sdk::ALLBlue::access_status(request)?.require(false)?;
                transport::start_classic(receiver.clone(), cached)
            }
            None => transport::start_with_access(
                transport::selector(transport)?,
                receiver.clone(),
                interactive,
            ),
        }
        .inspect_err(|_| receiver.stop())?;
        // SAFETY: validated storage receives ownership of this session.
        unsafe {
            output(
                out_discoverer,
                Box::into_raw(Box::new(Discoverer {
                    #[cfg(feature = "net")]
                    udp_match: None,
                    calls: receiver.calls.clone(),
                    backend,
                })),
            )
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_stop(p: *mut allblue_discoverer_t) {
    if !p.is_null() {
        guard((), || {
            // SAFETY: the owner releases the handle once; drain before freeing.
            unsafe {
                handle(p)?.calls.stop();
                handle(p)?.backend.stop();
                drop(Box::from_raw(p));
            }
            Ok(())
        });
    }
}
pub struct DiscoverWatcher(DeviceWatcher, Arc<AtomicBool>);

#[no_mangle]
pub unsafe extern "C" fn allblue_discover_watcher_open(
    transport: i32,
    queue_capacity: usize,
    on_readable: allblue_doorbell_fn,
    user_data: *mut c_void,
    out_watcher: *mut *mut allblue_discover_watcher_t,
) -> allblue_status_t {
    // SAFETY: forward the same borrowed callback context and writable output.
    unsafe {
        allblue_discover_watcher_open_with_access(
            transport,
            queue_capacity,
            0,
            ptr::null(),
            on_readable,
            user_data,
            out_watcher,
        )
    }
}

/// Starts a queued discovery session with optional user-initiated access.
/// The optional control must remain live until this function returns.
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_watcher_open_with_access(
    transport: i32,
    queue_capacity: usize,
    interactive: u8,
    control: *const transport::allblue_open_control_t,
    on_readable: allblue_doorbell_fn,
    user_data: *mut c_void,
    out_watcher: *mut *mut allblue_discover_watcher_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe {
            output(out_watcher, ptr::null_mut())?;
        }
        let t = transport::selector(transport)?;
        // SAFETY: the external caller retains this optional handle through startup.
        let control = unsafe { transport::clone_control(control) }?;
        let (enabled, bell) = doorbell(on_readable, Context(user_data));
        let w = DeviceWatcher::open(queue_capacity, bell, |sink| {
            transport::start_with_access_control(t, sink, interactive != 0, &control)
        })
        .inspect_err(|_| enabled.store(false, Ordering::Release))?;
        // SAFETY: validated storage receives the newly owned handle.
        unsafe {
            output(
                out_watcher,
                Box::into_raw(Box::new(DiscoverWatcher(w, enabled))),
            )
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_watcher_try_next(
    watcher: *mut allblue_discover_watcher_t,
    out_device: *mut *mut allblue_device_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows a live watcher and provides writable pointer storage.
        unsafe {
            output(out_device, ptr::null_mut())?;
            let watcher = &handle(watcher)?.0;
            while let Some(d) = watcher.try_next()? {
                if let Ok(item) = allblue_device_t::from_core(d) {
                    return output(out_device, device::devices(vec![item]));
                }
            }
        }
        Ok(())
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_watcher_close(p: *mut allblue_discover_watcher_t) {
    if !p.is_null() {
        guard((), || {
            // SAFETY: caller releases the live handle exactly once after other pull calls.
            unsafe {
                handle(p)?.1.store(false, Ordering::Release);
                handle(p)?.0.close();
                drop(Box::from_raw(p));
            }
            Ok(())
        });
    }
}
