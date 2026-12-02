use crate::socket_sys::invalid;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};
pub(super) const A: u16 = 1;
pub(super) const PTR: u16 = 12;
pub(super) const TXT: u16 = 16;
pub(super) const AAAA: u16 = 28;
pub(super) const SRV: u16 = 33;

pub(super) fn query(name: &str, kind: u16) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; 12];
    buf[5] = 1;
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(invalid("Invalid DNS label"));
        }
        buf.push(label.len() as u8);
        buf.extend_from_slice(label.as_bytes());
    }
    if buf.len() - 12 >= 255 {
        return Err(invalid("DNS name exceeds wire limit"));
    }
    buf.push(0);
    buf.extend(kind.to_be_bytes());
    buf.extend(1u16.to_be_bytes());
    Ok(buf)
}
fn name(data: &[u8], cursor: &mut usize) -> Option<String> {
    let mut pos = *cursor;
    let mut jumped = false;
    let mut out = String::new();
    // Each jump must point backward and the expanded name is bounded by RFC 1035.
    for _ in 0..128 {
        let len = usize::from(*data.get(pos)?);
        if len & 0xc0 == 0xc0 {
            let offset = ((len & 63) << 8) | usize::from(*data.get(pos + 1)?);
            if offset >= pos {
                return None;
            }
            if !jumped {
                *cursor = pos + 2;
                jumped = true
            }
            pos = offset;
            continue;
        }
        if len > 63 {
            return None;
        }
        pos += 1;
        if len == 0 {
            if !jumped {
                *cursor = pos
            }
            return Some(out);
        }
        let label = std::str::from_utf8(data.get(pos..pos + len)?).ok()?;
        if !out.is_empty() {
            out.push('.')
        }
        out.push_str(label);
        pos += len;
        if out.len() > 253 {
            return None;
        }
    }
    None
}
fn number(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(pos..pos + 2)?.try_into().ok()?))
}
#[derive(Clone, PartialEq)]
pub(super) enum Value {
    Ptr(String),
    Service(u16, String),
    Text(Vec<(String, Vec<u8>)>),
    Address(IpAddr),
}
pub(super) struct Record {
    pub owner: String,
    pub value: Value,
    pub ttl: u32,
}
pub(super) fn records(data: &[u8]) -> Option<Vec<Record>> {
    if data.len() < 12 || data[2] & 0xf8 != 0x80 || data[3] & 15 != 0 {
        return None;
    }
    let mut pos = 12;
    for _ in 0..number(data, 4)? {
        name(data, &mut pos)?;
        pos += 4
    }
    let count =
        u32::from(number(data, 6)?) + u32::from(number(data, 8)?) + u32::from(number(data, 10)?);
    let mut out = Vec::new();
    for _ in 0..count {
        let owner = name(data, &mut pos)?;
        let kind = number(data, pos)?;
        let class = number(data, pos + 2)? & 0x7fff;
        let ttl = u32::from_be_bytes(data.get(pos + 4..pos + 8)?.try_into().ok()?);
        let len = usize::from(number(data, pos + 8)?);
        pos += 10;
        let end = pos.checked_add(len)?;
        let bytes = data.get(pos..end)?;
        let value = match (class, kind) {
            (1, PTR) => {
                let s = name(data, &mut pos)?;
                if pos != end {
                    return None;
                }
                Some(Value::Ptr(s))
            }
            (1, SRV) if len >= 7 => {
                let port = number(data, pos + 4)?;
                pos += 6;
                let s = name(data, &mut pos)?;
                if pos != end {
                    return None;
                }
                Some(Value::Service(port, s))
            }
            (1, A) if len == 4 => Some(Value::Address(
                Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).into(),
            )),
            (1, AAAA) if len == 16 => Some(Value::Address(
                Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).into(),
            )),
            (1, TXT) => {
                let mut rest = bytes;
                let mut pairs = Vec::new();
                while let Some((&len, tail)) = rest.split_first() {
                    let part = tail.get(..usize::from(len))?;
                    let sep = part.iter().position(|b| *b == b'=').unwrap_or(part.len());
                    if sep > 0 {
                        pairs.push((
                            std::str::from_utf8(&part[..sep]).ok()?.to_owned(),
                            part.get(sep + 1..).unwrap_or_default().to_vec(),
                        ))
                    }
                    rest = &tail[usize::from(len)..];
                }
                Some(Value::Text(pairs))
            }
            _ => None,
        };
        pos = end;
        if let Some(value) = value {
            out.push(Record { owner, value, ttl })
        }
    }
    Some(out)
}
