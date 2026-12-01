use crate::MacAddress;

pub(super) fn format_address(address: u64) -> String {
    let [_, _, a, b, c, d, e, f] = address.to_be_bytes();
    MacAddress([a, b, c, d, e, f]).to_string()
}

pub(super) fn parse_address(id: &str) -> Option<u64> {
    let mut bytes = [0; 8];
    let mut parts = id.split(':');
    for byte in &mut bytes[2..] {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then(|| u64::from_be_bytes(bytes))
}
