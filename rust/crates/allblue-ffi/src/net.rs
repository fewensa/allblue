use crate::{abi::*, boundary::*, net_abi::*};
#[cfg(feature = "net")]
use allblue_core::Result;
#[cfg(not(feature = "net"))]
use allblue_core::{Error, ErrorCode};
#[cfg(feature = "net")]
use std::ffi::{c_char, CStr};
use std::{ffi::c_void, ptr};
#[cfg(feature = "net")]
#[path = "net_options.rs"]
pub(crate) mod options;
#[cfg(feature = "net")]
#[path = "net_receiver.rs"]
mod receiver;
#[cfg(feature = "net")]
pub(crate) unsafe fn text(p: *const c_char) -> Result<Option<String>> {
    if p.is_null() {
        return Ok(None);
    }
    // SAFETY: all non-null ABI strings are terminated and live for the call.
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map(|s| Some(s.into()))
        .map_err(|_| invalid("Invalid UTF-8 string"))
}
#[cfg(feature = "net")]
pub(crate) unsafe fn required(p: *const c_char) -> Result<String> {
    // SAFETY: the caller supplies a live string or null.
    unsafe { text(p) }?
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("Missing string"))
}
#[cfg(not(feature = "net"))]
pub(crate) fn unavailable() -> Error {
    Error::new(ErrorCode::Unsupported, "Network backend disabled")
}

/// Borrow the DNS-SD instance name during an allblue_discover_net callback.
#[no_mangle]
pub unsafe extern "C" fn allblue_net_service_instance_name(
    detail: *const allblue_net_detail_t,
) -> *const std::ffi::c_char {
    #[cfg(feature = "net")]
    // SAFETY: the caller passes the original borrowed callback pointer.
    unsafe {
        receiver::instance(detail)
    }
    #[cfg(not(feature = "net"))]
    {
        let _ = detail;
        ptr::null()
    }
}

macro_rules! opener {
    ($name:ident,$ty:ty,$open:ident) => {
        unsafe fn $name(opts: *const $ty, out: *mut *mut allblue_channel_t) -> allblue_status_t {
            status(|| {
                // SAFETY: caller provides writable output and initialized versioned inputs.
                unsafe {
                    output(out, ptr::null_mut())?;
                    let opts = versioned(opts)?;
                    #[cfg(feature = "net")]
                    {
                        let ch = options::$open(opts)?;
                        output(
                            out,
                            Box::into_raw(Box::new(crate::channel::ChannelHandle::new(ch))),
                        )
                    }
                    #[cfg(not(feature = "net"))]
                    {
                        let _ = opts;
                        Err(unavailable())
                    }
                }
            })
        }
    };
}
opener!(open_tcp, allblue_tcp_endpoint_t, tcp);
opener!(open_udp, allblue_udp_endpoint_t, udp);

#[no_mangle]
pub unsafe extern "C" fn allblue_open_tcp(
    opts: *const allblue_tcp_endpoint_t,
    out: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    // SAFETY: forward the caller's versioned endpoint and output slot.
    unsafe { open_tcp(opts, out) }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_open_udp(
    opts: *const allblue_udp_endpoint_t,
    out: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    // SAFETY: forward the caller's versioned endpoint and output slot.
    unsafe { open_udp(opts, out) }
}

/// The callback borrows one detail and its fields for the duration of the invocation.
/// Release the resulting scan with allblue_discover_stop.
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_net(
    opts: *const allblue_net_discovery_options_t,
    on_device: allblue_net_device_fn,
    user_data: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller supplies versioned inputs and an exclusive output slot.
        unsafe {
            output(out, ptr::null_mut())?;
            let opts = versioned(opts)?;
            #[cfg(feature = "net")]
            {
                let cfg = options::discovery(opts)?;
                let backend = receiver::start(cfg, on_device, Context(user_data))?;
                output(out, Box::into_raw(Box::new(backend)))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = (opts, on_device, user_data);
                Err(unavailable())
            }
        }
    })
}
