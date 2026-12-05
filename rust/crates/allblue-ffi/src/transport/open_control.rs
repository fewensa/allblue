use super::*;
use crate::{
    boundary::{guard, handle},
    flow::Parsers,
};
use allblue_core::{OpenControl, OpenRetry};
use allblue_sdk::{ALLBlue, Endpoint};
use std::{ffi::c_void, ptr, time::Duration};

#[allow(non_camel_case_types)]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_open_retry_t {
    pub struct_size: u32,
    pub max_attempts: u32,
    pub delay_ms: u32,
    pub timeout_ms: u32,
}
// SAFETY: this v1 structure contains only integer fields.
unsafe impl Versioned for allblue_open_retry_t {
    const V1_SIZE: usize = size_of::<Self>();
}

#[allow(non_camel_case_types)]
pub struct allblue_open_control_t(pub(super) OpenControl);

pub(crate) unsafe fn clone_control(raw: *const allblue_open_control_t) -> Result<OpenControl> {
    // SAFETY: the caller keeps the optional input handle live while it is cloned.
    unsafe { raw.as_ref() }.map_or_else(|| OpenControl::new(None), |c| Ok(c.0.clone()))
}

/// Start the total deadline before access preparation. Null retry selects one attempt.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_control_new(
    retry: *const allblue_open_retry_t,
    out: *mut *mut allblue_open_control_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller supplies writable output and a borrowed versioned retry or null.
        unsafe {
            output(out, ptr::null_mut())?;
            let retry = if retry.is_null() {
                None
            } else {
                let r = versioned(retry)?;
                Some(OpenRetry {
                    max_attempts: r.max_attempts,
                    delay: Duration::from_millis(r.delay_ms.into()),
                    timeout: Duration::from_millis(r.timeout_ms.into()),
                })
            };
            output(
                out,
                Box::into_raw(Box::new(allblue_open_control_t(OpenControl::new(retry)?))),
            )
        }
    })
}

/// Remaining budget rounded up to milliseconds, or UINT32_MAX for an unbounded control.
/// Returns TIMEOUT or CANCELLED as soon as the control expires or is cancelled.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_control_remaining(
    control: *const allblue_open_control_t,
    remaining_ms: *mut u32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: control stays live for this call and remaining_ms is writable.
        unsafe {
            output(remaining_ms, 0)?;
            let remaining = handle(control)?.0.remaining()?.map_or(u32::MAX, |t| {
                t.as_nanos().div_ceil(1_000_000).min(u32::MAX as u128) as u32
            });
            output(remaining_ms, remaining)
        }
    })
}

/// May run concurrently with an open or remaining-time query.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_control_cancel(control: *const allblue_open_control_t) {
    guard((), || {
        // SAFETY: caller keeps a non-null control live through this call.
        if let Some(c) = unsafe { control.as_ref() } {
            c.0.cancel();
        }
        Ok(())
    });
}

/// Free after all calls using this handle have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_control_free(control: *mut allblue_open_control_t) {
    guard((), || {
        if !control.is_null() {
            // SAFETY: caller transfers the live handle once with no outstanding borrows.
            drop(unsafe { Box::from_raw(control) });
        }
        Ok(())
    });
}

pub(super) unsafe fn parse(kind: i32, opts: *const c_void) -> Result<(Endpoint, Parsers)> {
    let _ = opts; // Feature-disabled targets still validate the selector.
                  // SAFETY: caller supplies the versioned structure matching kind and its borrowed fields.
    #[allow(unused_unsafe, unused_variables, unreachable_code)]
    unsafe {
        let endpoint: Endpoint = match kind {
            #[cfg(all(
                feature = "ble",
                any(
                    windows,
                    target_vendor = "apple",
                    target_os = "linux",
                    target_os = "android"
                )
            ))]
            1 => {
                let (ep, parsers) = ble::endpoint(versioned(opts.cast())?)?;
                return Ok((ep.into(), parsers));
            }
            #[cfg(all(
                feature = "classic",
                any(
                    windows,
                    target_vendor = "apple",
                    target_os = "linux",
                    target_os = "android"
                )
            ))]
            2 => classic::endpoint(versioned(opts.cast())?)?.into(),
            #[cfg(feature = "usb")]
            3 => usb::endpoint(versioned(opts.cast())?)?.into(),
            #[cfg(feature = "serial")]
            4 => serial::endpoint(versioned(opts.cast())?)?.into(),
            #[cfg(feature = "net")]
            5 => crate::net::options::tcp_endpoint(versioned(opts.cast())?)?.into(),
            #[cfg(feature = "net")]
            6 => crate::net::options::udp_endpoint(versioned(opts.cast())?)?.into(),
            #[allow(unreachable_patterns)]
            1..=6 => return Err(unsupported()),
            _ => return Err(invalid("Unknown endpoint kind")),
        };
        Ok((endpoint, Parsers::default()))
    }
}

pub(super) unsafe fn parse_open(kind: i32, opts: *const c_void) -> Result<(Endpoint, Parsers)> {
    #[cfg(target_os = "ios")]
    match kind {
        3 => return Err(ios_unsupported(Transport::Usb)),
        4 => return Err(ios_unsupported(Transport::Serial)),
        _ => {}
    }
    // SAFETY: the C caller supplies the versioned structure and its borrowed fields.
    unsafe { parse(kind, opts) }
}

/// Open an authorized target using a control created before access preparation.
/// typed_options points to BLE, Classic, USB, serial, TCP or UDP options for kinds 1..6.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_prepared_with_control(
    endpoint_kind: i32,
    typed_options: *const c_void,
    control: *const allblue_open_control_t,
    out: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller retains the control and options for this call and provides writable output.
        unsafe {
            output(out, ptr::null_mut())?;
            let control = &handle(control)?.0;
            control.remaining()?;
            let (endpoint, parsers) = parse_open(endpoint_kind, typed_options)?;
            match ALLBlue::open_prepared_with_control(endpoint, control) {
                Ok(ch) => output(
                    out,
                    Box::into_raw(Box::new(ChannelHandle {
                        core: ch.into(),
                        parsers,
                    })),
                ),
                Err(e) => {
                    parsers.close();
                    Err(e)
                }
            }
        }
    })
}
