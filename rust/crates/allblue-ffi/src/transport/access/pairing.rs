use crate::boundary::{invalid, Context};
use allblue_core::{Error, ErrorCode, Result};
use allblue_sdk::classic::{PairingChallenge, PairingHandler, PairingResponse};
use std::ffi::{c_char, c_void, CString};
use std::sync::Arc;

pub(super) fn handler(
    callback: super::allblue_pairing_challenge_fn,
    user: *mut c_void,
) -> Option<Arc<dyn PairingHandler>> {
    callback.map(|callback| {
        Arc::new(Handler {
            callback,
            user: Context(user),
        }) as Arc<dyn PairingHandler>
    })
}

struct Handler {
    callback: extern "C" fn(
        i32,
        *const c_char,
        *const c_char,
        i32,
        *mut c_char,
        usize,
        *mut c_void,
    ) -> i32,
    user: Context,
}

impl PairingHandler for Handler {
    fn respond(&self, device_id: &str, challenge: PairingChallenge<'_>) -> Result<PairingResponse> {
        let id = CString::new(device_id).map_err(|_| invalid("Invalid pairing identity"))?;
        let (kind, display, passkey) = match challenge {
            PairingChallenge::RequestPin => (1, None, -1),
            PairingChallenge::Confirm { passkey } => (2, None, passkey.map_or(-1, |n| n as i32)),
            PairingChallenge::DisplayPin(text) => (
                3,
                Some(CString::new(text).map_err(|_| invalid("Invalid display PIN"))?),
                -1,
            ),
        };
        let mut pin = [0u8; 256];
        let response = (self.callback)(
            kind,
            id.as_ptr(),
            display.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            passkey,
            pin.as_mut_ptr().cast(),
            pin.len(),
            self.user.ptr(),
        );
        match response {
            0 => Ok(PairingResponse::Reject),
            1 if kind != 1 => Ok(PairingResponse::Accept),
            2 if kind == 1 => {
                let end = pin
                    .iter()
                    .position(|&b| b == 0)
                    .filter(|&n| n > 0)
                    .ok_or_else(|| invalid("Expected a terminated pairing PIN"))?;
                let text = std::str::from_utf8(&pin[..end])
                    .map_err(|_| invalid("Expected UTF-8 pairing PIN"))?;
                Ok(PairingResponse::Pin(text.to_owned()))
            }
            -4 => Err(Error::timeout()),
            -11 => Err(Error::new(
                ErrorCode::Cancelled,
                "Pairing challenge cancelled",
            )),
            _ => Err(invalid("Unexpected pairing response")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    extern "C" fn request(
        kind: i32,
        id: *const c_char,
        _: *const c_char,
        passkey: i32,
        out: *mut c_char,
        capacity: usize,
        ctx: *mut c_void,
    ) -> i32 {
        // SAFETY: Handler lends its NUL-terminated device identity for the callback.
        if unsafe { CStr::from_ptr(id) }.to_bytes() != b"target" {
            return -11;
        }
        if kind == 2 && passkey == 123456 {
            return 1;
        }
        if kind == 1 && capacity >= 5 && ctx.is_null() {
            // SAFETY: the handler provided at least five writable bytes for the PIN.
            unsafe {
                std::ptr::copy_nonoverlapping(c"1234".as_ptr(), out, 5);
            }
            return 2;
        }
        0
    }

    #[test]
    fn callback_receives_scoped_target_and_challenge() -> Result<()> {
        let callback = handler(Some(request), std::ptr::null_mut())
            .ok_or_else(|| invalid("Expected a handler"))?;
        assert!(
            matches!(callback.respond("target", PairingChallenge::RequestPin)?, PairingResponse::Pin(pin) if pin == "1234")
        );
        assert!(matches!(
            callback.respond(
                "target",
                PairingChallenge::Confirm {
                    passkey: Some(123456)
                }
            )?,
            PairingResponse::Accept
        ));
        assert!(matches!(
            callback.respond("target", PairingChallenge::DisplayPin("7890"))?,
            PairingResponse::Reject
        ));
        assert!(
            matches!(callback.respond("other", PairingChallenge::RequestPin), Err(e) if e.code() == ErrorCode::Cancelled)
        );
        Ok(())
    }
}
