#![allow(non_camel_case_types)]
use super::{
    open_control::{clone_control, parse, parse_open},
    *,
};
use crate::boundary::{guard, handle};
use allblue_core::{AccessStatus, OpenControl};
use allblue_sdk::{ALLBlue, AccessRequest, Endpoint};
use std::ffi::{c_char, c_void, CString};
use std::ptr;

mod owned;
mod pairing_dialog;
use owned::OwnedEndpoint;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct allblue_endpoint_t {
    pub struct_size: u32,
    /// BLE=1, Classic=2, USB=3, Serial=4, TCP=5, UDP=6.
    pub kind: i32,
    /// Borrowed typed open options matching kind.
    pub options: *const c_void,
}
#[derive(Clone, Copy)]
#[repr(C)]
pub struct allblue_open_options_t {
    pub struct_size: u32,
    pub interactive: u8,
    /// Optional borrowed control started before access. May be cancelled concurrently.
    pub control: *const allblue_open_control_t,
}
/// Kinds: 1 request PIN, 2 confirm (passkey -1 if absent), 3 display PIN.
/// Return 0 reject, 1 accept, 2 PIN (NUL-terminated UTF-8 in pin_out), -4 timeout, or -11 cancel.
/// All pointers are borrowed for this single callback only.
pub type allblue_pairing_challenge_fn = Option<
    extern "C" fn(
        kind: i32,
        device_id: *const std::ffi::c_char,
        display_pin: *const std::ffi::c_char,
        passkey_or_minus_one: i32,
        pin_out: *mut std::ffi::c_char,
        pin_capacity: usize,
        user_data: *mut c_void,
    ) -> i32,
>;

#[cfg(feature = "classic")]
mod pairing;
#[derive(Clone, Copy)]
#[repr(C)]
pub struct allblue_access_request_t {
    pub struct_size: u32,
    pub operation: i32,
    /// Used only by the Discover operation.
    pub transport: i32,
    pub endpoint: *const allblue_endpoint_t,
    pub control: *const allblue_open_control_t,
    /// Optional per-request handler, used only for interactive Classic pairing.
    pub challenge: allblue_pairing_challenge_fn,
    pub user_data: *mut c_void,
}

// SAFETY: v1 endpoint, request and option structures contain only integers and raw pointers.
unsafe impl Versioned for allblue_endpoint_t {
    const V1_SIZE: usize = size_of::<Self>();
}
// SAFETY: the C v1 prefix is the current struct and contains no references.
unsafe impl Versioned for allblue_open_options_t {
    const V1_SIZE: usize = size_of::<Self>();
}
// SAFETY: every field in this v1 prefix permits a zero bit pattern.
unsafe impl Versioned for allblue_access_request_t {
    const V1_SIZE: usize = std::mem::offset_of!(Self, challenge);
}

pub struct allblue_access_result_t {
    state: AccessStatus,
    target: Option<OwnedEndpoint>,
    message: Option<CString>,
}

/// Authorize the exact target once and open it under the same retry/deadline control.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_with_options(
    endpoint: *const allblue_endpoint_t,
    options: *const allblue_open_options_t,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: all input structures and callback contexts are borrowed for the call;
        // the resulting channel retains any configured flow callback until close.
        unsafe {
            output(out_ch, ptr::null_mut())?;
            let (interactive, scope) = if options.is_null() {
                (false, OpenControl::new(None)?)
            } else {
                let opts = versioned(options)?;
                (opts.interactive != 0, clone_control(opts.control)?)
            };
            scope.remaining()?;
            let ep = versioned(endpoint)?;
            let (target, parsers) = parse(ep.kind, ep.options)?;
            match ALLBlue::open_with_access_control(target, interactive, &scope) {
                Ok(ch) => output(
                    out_ch,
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

unsafe fn evaluate(
    raw: *const allblue_access_request_t,
    interactive: bool,
    out: *mut *mut allblue_access_result_t,
) -> Result<()> {
    // SAFETY: caller provides writable output and a live request with operation-matched options.
    unsafe {
        output(out, ptr::null_mut())?;
        let req = versioned(raw)?;
        let control = clone_control(req.control)?;
        if let Err(error) = control.remaining() {
            let state = AccessStatus::from_host_error(error, interactive)?;
            return output(
                out,
                Box::into_raw(Box::new(allblue_access_result_t {
                    state,
                    target: None,
                    message: None,
                })),
            );
        }
        let mut input = None;
        let request = match req.operation {
            1 => AccessRequest::discover(selector(req.transport)?),
            5 => AccessRequest::local_network(),
            2..=4 => {
                let ep = versioned(req.endpoint)?;
                if req.operation == 4 && ep.kind != Transport::Classic as i32 {
                    return Err(invalid("Pairing requires a Classic endpoint"));
                }
                let (target, _parsers) = match parse(ep.kind, ep.options) {
                    Err(error) if error.code() == ErrorCode::Unsupported => {
                        return output(
                            out,
                            Box::into_raw(Box::new(allblue_access_result_t {
                                state: AccessStatus::Unsupported,
                                target: None,
                                message: CString::new(error.message()).ok(),
                            })),
                        );
                    }
                    parsed => parsed?,
                };
                input = Some(ep);
                match (req.operation, target) {
                    (2, target) => AccessRequest::open(target),
                    (3, target) => AccessRequest::select(target),
                    #[cfg(feature = "classic")]
                    (4, Endpoint::Classic(ep)) => {
                        match pairing::handler(req.challenge, req.user_data).filter(|_| interactive)
                        {
                            Some(handler) => AccessRequest::pair_with_handler(ep, handler),
                            None => AccessRequest::pair(ep),
                        }
                    }
                    _ => return Err(invalid("Pairing requires a Classic endpoint")),
                }
            }
            _ => return Err(invalid("Unknown access operation")),
        };
        let result = ALLBlue::access_with_control(request, interactive, &control)?;
        let target = match (input, result.endpoint) {
            (Some(ep), Some(target)) => Some(OwnedEndpoint::copy(ep, target)?),
            _ => None,
        };
        output(
            out,
            Box::into_raw(Box::new(allblue_access_result_t {
                state: result.status,
                target,
                message: result
                    .message
                    .and_then(|message| CString::new(message).ok()),
            })),
        )
    }
}

/// May request platform interaction. A successful ABI call returns an owned outcome.
#[no_mangle]
pub unsafe extern "C" fn allblue_request_access(
    request: *const allblue_access_request_t,
    out: *mut *mut allblue_access_result_t,
) -> allblue_status_t {
    // SAFETY: forwarded under the public request/output lifetime contract.
    status(|| unsafe { evaluate(request, true, out) })
}

/// Read the same prerequisites without starting a prompt, picker or pairing request.
#[no_mangle]
pub unsafe extern "C" fn allblue_access_status(
    request: *const allblue_access_request_t,
    out: *mut *mut allblue_access_result_t,
) -> allblue_status_t {
    // SAFETY: forwarded under the public request/output lifetime contract.
    status(|| unsafe { evaluate(request, false, out) })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_access_result_status(
    result: *const allblue_access_result_t,
) -> i32 {
    // SAFETY: the caller keeps the result live during this query.
    guard(AccessStatus::Unknown as i32, || {
        // SAFETY: the foreign caller retains this result through the access.
        Ok(unsafe { handle(result) }?.state as i32)
    })
}

/// Borrow the optional diagnostic until result_free. Null when there is no message.
#[no_mangle]
pub unsafe extern "C" fn allblue_access_result_message(
    result: *const allblue_access_result_t,
) -> *const c_char {
    guard(ptr::null(), || {
        // SAFETY: the foreign caller retains this result through the access.
        let result = unsafe { handle(result)? };
        Ok(result
            .message
            .as_ref()
            .map_or(ptr::null(), |message| message.as_ptr()))
    })
}

/// Borrow the prepared descriptor until result_free. Null when there is no ready target.
/// Callback contexts supplied in endpoint options retain their usual caller-owned lifetime.
#[no_mangle]
pub unsafe extern "C" fn allblue_access_result_endpoint(
    result: *const allblue_access_result_t,
) -> *const allblue_endpoint_t {
    // SAFETY: returned storage belongs to the result, retained by the caller.
    guard(ptr::null(), || {
        // SAFETY: the foreign caller retains this result through the access.
        Ok(unsafe { handle(result) }?
            .target
            .as_ref()
            .map_or(ptr::null(), |t| &t.descriptor))
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_access_result_free(result: *mut allblue_access_result_t) {
    guard((), || {
        if !result.is_null() {
            // SAFETY: caller returns exactly one owned result after all borrows end.
            drop(unsafe { Box::from_raw(result) });
        }
        Ok(())
    });
}
