#![allow(non_camel_case_types)]
use super::{allblue_access_request_t, allblue_access_result_t, evaluate};
use crate::boundary::{guard, handle, invalid, output, status, versioned};
use crate::transport::open_control::allblue_open_control_t;
use allblue_core::{Error, ErrorCode, OpenControl, OpenRetry, Result};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[repr(C)]
pub struct allblue_pairing_prompt_t {
    pub ticket: u64,
    pub kind: i32,
    pub passkey_or_minus_one: i32,
    pub device_id: *const c_char,
    pub display_pin: *const c_char,
}

struct Prompt {
    ticket: u64,
    kind: i32,
    passkey: i32,
    device: CString,
    display: Option<CString>,
}
#[repr(C)]
struct OwnedPrompt {
    raw: allblue_pairing_prompt_t,
    _device: CString,
    _display: Option<CString>,
}
impl Prompt {
    fn owned(&self) -> Box<OwnedPrompt> {
        let device = self.device.clone();
        let display = self.display.clone();
        Box::new(OwnedPrompt {
            raw: allblue_pairing_prompt_t {
                ticket: self.ticket,
                kind: self.kind,
                passkey_or_minus_one: self.passkey,
                device_id: device.as_ptr(),
                display_pin: display.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            },
            _device: device,
            _display: display,
        })
    }
}
enum Reply {
    Reject,
    Accept,
    Pin(CString),
    Cancel,
}
struct Pending {
    prompt: Prompt,
    delivered: bool,
    reply: Option<Reply>,
}
#[derive(Default)]
struct State {
    started: bool,
    finished: bool,
    last_ticket: u64,
    pending: Option<Pending>,
}
pub struct allblue_pairing_dialog_t {
    control: allblue_open_control_t,
    state: Mutex<State>,
    changed: Condvar,
}
impl allblue_pairing_dialog_t {
    fn new(timeout: Duration) -> Result<Self> {
        Ok(Self {
            control: allblue_open_control_t(OpenControl::new(Some(OpenRetry {
                max_attempts: 1,
                delay: Duration::ZERO,
                timeout,
            }))?),
            state: Mutex::default(),
            changed: Condvar::new(),
        })
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn begin(&self) -> Result<Run<'_>> {
        let mut state = self.state();
        if state.started {
            return Err(invalid("Pairing dialog is single-use"));
        }
        state.started = true;
        Ok(Run(self))
    }
    fn cancel(&self) {
        self.control.0.cancel();
        // Synchronize with a waiter checking the control under this mutex.
        let _state = self.state();
        self.changed.notify_all();
    }
    fn respond(&self, mut prompt: Prompt) -> Result<Reply> {
        let mut state = self.state();
        self.control.0.remaining()?;
        if state.finished || !state.started || state.pending.is_some() {
            return Err(Error::new(
                ErrorCode::Busy,
                "Pairing dialog cannot admit a prompt",
            ));
        }
        state.last_ticket = state
            .last_ticket
            .checked_add(1)
            .ok_or_else(|| invalid("Pairing ticket overflow"))?;
        prompt.ticket = state.last_ticket;
        state.pending = Some(Pending {
            prompt,
            delivered: false,
            reply: None,
        });
        let result = loop {
            let remaining = match self.control.0.remaining() {
                Ok(Some(remaining)) => remaining,
                Ok(None) => break Err(invalid("Pairing dialog needs a deadline")),
                Err(error) => break Err(error),
            };
            let Some(pending) = state.pending.as_mut() else {
                break Err(Error::new(ErrorCode::Cancelled, "Pairing dialog ended"));
            };
            if let Some(reply) = pending.reply.take() {
                break Ok(reply);
            }
            state = self
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        state.pending = None;
        result
    }
    fn reply(&self, ticket: u64, reply: Reply) -> Result<()> {
        let mut state = self.state();
        self.control.0.remaining()?;
        let pending = state
            .pending
            .as_mut()
            .filter(|p| p.prompt.ticket == ticket && p.delivered && p.reply.is_none())
            .ok_or_else(|| {
                Error::new(ErrorCode::NotFound, "Pairing prompt is no longer pending")
            })?;
        match &reply {
            Reply::Accept if pending.prompt.kind == 1 => {
                return Err(invalid("This prompt requires a PIN"))
            }
            Reply::Pin(_) if pending.prompt.kind != 1 => {
                return Err(invalid("This prompt does not accept a PIN"))
            }
            _ => {}
        }
        pending.reply = Some(reply);
        self.changed.notify_all();
        Ok(())
    }
}

struct Run<'a>(&'a allblue_pairing_dialog_t);
impl Drop for Run<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.finished = true;
        state.pending = None;
        self.0.changed.notify_all();
    }
}

extern "C" fn prompt(
    kind: i32,
    device: *const c_char,
    display: *const c_char,
    passkey: i32,
    pin_out: *mut c_char,
    capacity: usize,
    ctx: *mut c_void,
) -> i32 {
    // All pointers are held by the synchronous challenge boundary for this call.
    guard(-11, || {
        // SAFETY: this callback is registered only with a live dialog, UTF-8 strings and buffer.
        let dialog = unsafe { handle(ctx.cast::<allblue_pairing_dialog_t>()) }?;
        // SAFETY: the challenge callback supplies a non-null terminated device identity.
        let device = unsafe { CStr::from_ptr(device) }.to_owned();
        let display = (!display.is_null()).then(|| {
            // SAFETY: a present display PIN is terminated and borrowed for the callback.
            unsafe { CStr::from_ptr(display) }.to_owned()
        });
        let reply = dialog.respond(Prompt {
            ticket: 0,
            kind,
            passkey,
            device,
            display,
        });
        match reply {
            Ok(Reply::Reject) => Ok(0),
            Ok(Reply::Accept) => Ok(1),
            Ok(Reply::Cancel) => Ok(-11),
            Ok(Reply::Pin(pin)) if pin.as_bytes_with_nul().len() <= capacity => {
                // SAFETY: the challenge callback supplies capacity writable bytes in pin_out.
                unsafe {
                    ptr::copy_nonoverlapping(pin.as_ptr(), pin_out, pin.as_bytes_with_nul().len())
                };
                Ok(2)
            }
            Err(error) if error.code() == ErrorCode::Timeout => Ok(-4),
            _ => Ok(-11),
        }
    })
}

/// Allocates one managed pairing dialog with a monotonic timeout.
#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_dialog_new(
    timeout_ms: u32,
    out: *mut *mut allblue_pairing_dialog_t,
) -> i32 {
    status(|| {
        // SAFETY: caller provides writable handle storage.
        unsafe { output(out, ptr::null_mut()) }?;
        let dialog = allblue_pairing_dialog_t::new(Duration::from_millis(timeout_ms.into()))?;
        // SAFETY: output was validated and receives ownership of a new dialog.
        unsafe { output(out, Box::into_raw(Box::new(dialog))) }
    })
}

/// Performs one interactive Classic pairing request. Poll prompts concurrently.
#[no_mangle]
pub unsafe extern "C" fn allblue_request_access_with_pairing_dialog(
    request: *const allblue_access_request_t,
    dialog: *const allblue_pairing_dialog_t,
    out: *mut *mut allblue_access_result_t,
) -> i32 {
    status(|| {
        // SAFETY: the caller keeps the request, its endpoint, and the dialog live through this call.
        unsafe { output(out, ptr::null_mut()) }?;
        // SAFETY: the request is a caller-borrowed versioned structure.
        let mut adapted = unsafe { versioned(request) }?;
        if adapted.operation != 4 || !adapted.control.is_null() || adapted.challenge.is_some() {
            return Err(invalid(
                "Expected a Classic pairing request without another handler or control",
            ));
        }
        // SAFETY: the caller keeps the dialog live throughout this call.
        let dialog = unsafe { handle(dialog) }?;
        let _run = dialog.begin()?;
        adapted.struct_size = size_of::<allblue_access_request_t>() as u32;
        adapted.control = &dialog.control;
        adapted.challenge = Some(prompt);
        adapted.user_data = ptr::from_ref(dialog).cast_mut().cast();
        // SAFETY: all adapted fields live through evaluate, and output was validated.
        unsafe { evaluate(&adapted, true, out) }
    })
}

/// Takes one owned prompt, writing null when no new prompt is available.
#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_dialog_take(
    dialog: *const allblue_pairing_dialog_t,
    out: *mut *mut allblue_pairing_prompt_t,
) -> i32 {
    status(|| {
        // SAFETY: caller borrows its live dialog and supplies writable prompt storage.
        unsafe { output(out, ptr::null_mut()) }?;
        // SAFETY: the caller keeps the dialog live throughout this call.
        let dialog = unsafe { handle(dialog) }?;
        let mut state = dialog.state();
        if state.finished {
            return Ok(());
        }
        dialog.control.0.remaining()?;
        if let Some(pending) = state.pending.as_mut().filter(|p| !p.delivered) {
            pending.delivered = true;
            // SAFETY: output is validated and receives the new repr(C) owner.
            unsafe { output(out, Box::into_raw(pending.prompt.owned()).cast()) }?;
        }
        Ok(())
    })
}

/// Submits a single reply. Values match the synchronous pairing challenge callback.
#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_dialog_reply(
    dialog: *const allblue_pairing_dialog_t,
    ticket: u64,
    decision: i32,
    pin: *const c_char,
) -> i32 {
    status(|| {
        // SAFETY: the caller keeps the dialog live throughout this call.
        let dialog = unsafe { handle(dialog) }?;
        let reply = match decision {
            0 => Reply::Reject,
            1 => Reply::Accept,
            2 if !pin.is_null() => {
                // SAFETY: caller lends a NUL-terminated PIN for this call.
                let pin = unsafe { CStr::from_ptr(pin) };
                if pin.to_bytes().is_empty() || pin.to_bytes().len() > 255 || pin.to_str().is_err()
                {
                    return Err(invalid("Expected a UTF-8 pairing PIN of 1–255 bytes"));
                }
                Reply::Pin(pin.to_owned())
            }
            -11 => Reply::Cancel,
            _ => return Err(invalid("Unexpected pairing response")),
        };
        dialog.reply(ticket, reply)
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_prompt_free(prompt: *mut allblue_pairing_prompt_t) {
    if !prompt.is_null() {
        // SAFETY: the C representation is the first field of the original owned allocation.
        drop(unsafe { Box::from_raw(prompt.cast::<OwnedPrompt>()) });
    }
}

/// Cancels a running pairing operation and wakes any pending prompt.
#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_dialog_cancel(dialog: *const allblue_pairing_dialog_t) {
    guard((), || {
        // SAFETY: caller keeps the dialog live until cancellation returns.
        unsafe { handle(dialog) }?.cancel();
        Ok(())
    });
}

/// Releases a dialog after all calls borrowing it have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_pairing_dialog_free(dialog: *mut allblue_pairing_dialog_t) {
    if !dialog.is_null() {
        // SAFETY: the caller returns its unique owned allocation after its borrows have ended.
        drop(unsafe { Box::from_raw(dialog) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn confirmation() -> Prompt {
        Prompt {
            ticket: 0,
            kind: 2,
            passkey: 123456,
            device: c"target".to_owned(),
            display: None,
        }
    }

    fn take(dialog: &allblue_pairing_dialog_t) -> Result<u64> {
        loop {
            let mut out = ptr::null_mut();
            // SAFETY: the dialog and output outlive this call, and owned prompts are freed once.
            let code = unsafe { allblue_pairing_dialog_take(dialog, &mut out) };
            assert_eq!(code, 0);
            if !out.is_null() {
                // SAFETY: out points at a newly owned prompt whose strings are live until free.
                let ticket = unsafe {
                    let ticket = (*out).ticket;
                    assert_eq!((*out).passkey_or_minus_one, 123456);
                    assert_eq!(CStr::from_ptr((*out).device_id), c"target");
                    allblue_pairing_prompt_free(out);
                    ticket
                };
                return Ok(ticket);
            }
            dialog.control.0.remaining()?;
            thread::yield_now();
        }
    }

    #[test]
    fn exact_ticket_is_delivered_and_consumed_once() -> Result<()> {
        let dialog = allblue_pairing_dialog_t::new(Duration::from_secs(2))?;
        let _run = dialog.begin()?;
        assert!(dialog.begin().is_err());
        thread::scope(|scope| {
            let worker = scope.spawn(|| dialog.respond(confirmation()));
            let ticket = take(&dialog)?;
            assert!(
                matches!(dialog.reply(ticket + 1, Reply::Accept), Err(e) if e.code() == ErrorCode::NotFound)
            );
            assert!(
                matches!(dialog.reply(ticket, Reply::Pin(c"1234".to_owned())), Err(e) if e.code() == ErrorCode::InvalidArg)
            );
            dialog.reply(ticket, Reply::Accept)?;
            assert!(dialog.reply(ticket, Reply::Accept).is_err());
            assert!(matches!(worker.join(), Ok(Ok(Reply::Accept))));
            Ok(())
        })
    }

    #[test]
    fn cancellation_and_expiry_reject_late_prompts() -> Result<()> {
        for cancelled in [false, true] {
            let dialog = allblue_pairing_dialog_t::new(Duration::from_millis(if cancelled {
                2000
            } else {
                100
            }))?;
            let _run = dialog.begin()?;
            thread::scope(|scope| {
                let worker = scope.spawn(|| dialog.respond(confirmation()));
                let ticket = take(&dialog)?;
                if cancelled {
                    dialog.cancel();
                }
                let expected = if cancelled {
                    ErrorCode::Cancelled
                } else {
                    ErrorCode::Timeout
                };
                assert!(matches!(worker.join(), Ok(Err(e)) if e.code() == expected));
                assert!(
                    matches!(dialog.reply(ticket, Reply::Accept), Err(e) if e.code() == expected)
                );
                Ok::<(), Error>(())
            })?;
        }
        Ok(())
    }
}
