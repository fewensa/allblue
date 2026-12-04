use crate::transport::allblue_open_control_t;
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

#[cfg(feature = "net")]
fn observed_address(addr: Option<std::net::SocketAddr>) -> ([c_char; 46], u16, u32) {
    let mut ip = [0; 46];
    let Some(addr) = addr else { return (ip, 0, 0) };
    for (dst, byte) in ip.iter_mut().zip(addr.ip().to_string().bytes()) {
        *dst = byte as c_char;
    }
    let scope = match addr {
        std::net::SocketAddr::V6(v6) => v6.scope_id(),
        _ => 0,
    };
    (ip, addr.port(), scope)
}

/// Copy the observed TCP addresses. The handle can be closed but must still be live.
/// Returns UNSUPPORTED for other channel types.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_net_info(
    channel: *const allblue_channel_t,
    out: *mut allblue_net_info_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller keeps channel live for the call.
        let ch = unsafe { handle(channel)? };
        #[cfg(feature = "net")]
        {
            let driver = ch
                .core
                .driver_as::<allblue_net::TcpChannelDriver>()
                .ok_or_else(|| {
                    allblue_core::Error::new(
                        allblue_core::ErrorCode::Unsupported,
                        "No TCP socket metadata",
                    )
                })?;
            let info = driver.net_info();
            let (local_ip, local_port, local_scope_id) = observed_address(info.local);
            let (remote_ip, remote_port, remote_scope_id) = observed_address(info.remote);
            // SAFETY: caller supplies exclusive output storage for a complete snapshot.
            unsafe {
                output(
                    out,
                    allblue_net_info_t {
                        local_ip,
                        remote_ip,
                        local_port,
                        remote_port,
                        local_scope_id,
                        remote_scope_id,
                    },
                )
            }
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = (ch, out);
            Err(unavailable())
        }
    })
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
    // SAFETY: the legacy entry borrows the caller's options and output for this call.
    unsafe { discover_net(opts, None, on_device, user_data, out) }
}

/// Prepare common host access, then start the configured network discovery operation.
/// The optional startup control is borrowed only until this function returns.
#[no_mangle]
pub unsafe extern "C" fn allblue_discover_net_with_access(
    opts: *const allblue_net_discovery_options_t,
    interactive: u8,
    control: *const allblue_open_control_t,
    on_device: allblue_net_device_fn,
    user_data: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> allblue_status_t {
    // SAFETY: forward the options, live startup control and exclusive output slot.
    unsafe {
        discover_net(
            opts,
            Some((interactive != 0, control)),
            on_device,
            user_data,
            out,
        )
    }
}

unsafe fn discover_net(
    opts: *const allblue_net_discovery_options_t,
    access: Option<(bool, *const allblue_open_control_t)>,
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
                let control = if let Some((interactive, control)) = access {
                    let control = crate::transport::clone_control(control)?;
                    control.remaining()?;
                    allblue_sdk::ALLBlue::access_with_control(
                        allblue_sdk::AccessRequest::discover(allblue_core::Transport::Net),
                        interactive,
                        &control,
                    )?
                    .status
                    .require(interactive)?;
                    control.remaining()?;
                    Some(control)
                } else {
                    None
                };
                let backend = receiver::start(cfg, on_device, Context(user_data), &opts)?;
                if let Some(control) = control {
                    if let Err(error) = control.remaining() {
                        backend.calls.stop();
                        backend.backend.stop();
                        return Err(error);
                    }
                }
                output(out, Box::into_raw(Box::new(backend)))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = (opts, access, on_device, user_data);
                Err(unavailable())
            }
        }
    })
}

/// Stop this discovery's pending UDP probes after its asynchronous consumer accepted a reply.
/// The caller must retain the discoverer for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn allblue_net_accept_udp(
    scan: *const allblue_discoverer_t,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "net")]
        {
            // SAFETY: the caller retains this scan until the acknowledgement returns.
            let scan = unsafe { handle(scan)? };
            let ack = scan
                .udp_match
                .as_ref()
                .ok_or_else(|| invalid("Scan has no deferred UDP match"))?;
            ack.accept();
            Ok(())
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = scan;
            Err(unavailable())
        }
    })
}

/// Enumerate active IPv4 addresses synchronously. Each row is borrowed during its callback.
#[no_mangle]
pub extern "C" fn allblue_net_interfaces(
    notify: allblue_net_interface_fn,
    ctx: *mut c_void,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "net")]
        {
            let notify = notify.ok_or_else(|| invalid("Missing interface callback"))?;
            for link in allblue_net::interfaces()? {
                let b = link.binding;
                let name = b
                    .interface_name
                    .map(std::ffi::CString::new)
                    .transpose()
                    .map_err(|_| invalid("Invalid interface name"))?;
                let ip = b
                    .local_ip
                    .map(|v| std::ffi::CString::new(v.to_string()))
                    .transpose()
                    .map_err(|_| invalid("Invalid local address"))?;
                let row = allblue_net_interface_t {
                    bind: allblue_network_binding_t {
                        interface_name: name.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
                        local_ip: ip.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
                        interface_index: b.interface_index.unwrap_or(0),
                        network_handle: b.android_network_handle.unwrap_or(0),
                    },
                    prefix_len: link.prefix_len,
                    kind: link.kind as i32,
                };
                notify(&row, ctx);
            }
            Ok(())
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = (notify, ctx);
            Err(unavailable())
        }
    })
}
