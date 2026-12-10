#[cfg(any(windows, test))]
use crate::{HidError, HidErrorCode, HidResult};
#[cfg(any(windows, test))]
pub(crate) fn padded(len: usize, id: u8, data: &[u8]) -> HidResult<Vec<u8>> {
    if len == 0 {
        return Err(HidError::new(
            HidErrorCode::Unsupported,
            "Report type unavailable",
        ));
    }
    if data.len() >= len {
        return Err(HidError::new(
            HidErrorCode::PacketTooBig,
            "HID report exceeds collection size",
        ));
    }
    let mut raw = vec![0; len];
    raw[0] = id;
    raw[1..1 + data.len()].copy_from_slice(data);
    Ok(raw)
}

#[cfg(any(target_os = "macos", target_os = "android", target_env = "ohos", test))]
pub(crate) fn numbered(id: u8, data: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(data.len() + usize::from(id != 0));
    if id != 0 {
        raw.push(id);
    }
    raw.extend_from_slice(data);
    raw
}

#[cfg(test)]
#[path = "../../tests/unit/framing.rs"]
mod tests;
