#![forbid(unsafe_code)]

pub(super) fn split_manufacturer(bytes: &[u8]) -> Option<(u16, Vec<u8>)> {
    let (id, payload) = bytes.split_first_chunk::<2>()?;
    Some((u16::from_le_bytes(*id), payload.to_vec()))
}
