#![forbid(unsafe_code)]
use crate::{
    backend::{select_endpoints, BulkEndpoints, UsbInterface},
    UsbEndpoint,
};
use allblue_core::{Error, ErrorCode, Result};

#[derive(Debug)]
pub struct Layout {
    pub endpoints: BulkEndpoints,
    pub in_packet_size: usize,
    pub class: u8,
    pub control_interface: Option<u8>,
}

/// Parse one complete configuration, retaining endpoint sizes per alternate setting.
pub fn parse_configuration(
    bytes: &[u8],
    endpoint: &UsbEndpoint,
    accept: impl Fn(&UsbInterface) -> bool,
) -> Result<Layout> {
    let invalid = || Error::new(ErrorCode::Io, "Malformed USB configuration");
    if bytes.len() < 9
        || bytes[0] < 9
        || bytes[1] != 2
        || usize::from(u16::from_le_bytes([bytes[2], bytes[3]])) != bytes.len()
    {
        return Err(invalid());
    }
    let mut interfaces = Vec::<UsbInterface>::new();
    let mut sizes = Vec::new();
    let mut control = Vec::new();
    let mut unions = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let len = usize::from(rest[0]);
        if len < 2 || len > rest.len() {
            return Err(invalid());
        }
        let (d, next) = rest.split_at(len);
        rest = next;
        match d[1] {
            4 if len >= 9 => {
                interfaces.push(UsbInterface {
                    number: d[2],
                    alternate: d[3],
                    class: d[5],
                    bulk_endpoints: Vec::new(),
                });
                if d[5..7] == [2, 2] {
                    control.push(d[2]);
                }
            }
            5 if len >= 7 => {
                let i = interfaces.last_mut().ok_or_else(invalid)?;
                if d[3] & 3 == 2 {
                    let size = u16::from_le_bytes([d[4], d[5]]) & 0x7ff;
                    if size == 0 {
                        return Err(invalid());
                    }
                    i.bulk_endpoints.push(d[2]);
                    sizes.push((i.number, i.alternate, d[2], usize::from(size)));
                }
            }
            4 | 5 => return Err(invalid()),
            0x24 if len >= 5 && d[2] == 6 => {
                unions.extend(d[4..].iter().map(|&data| (data, d[3])));
            }
            _ => {}
        }
    }
    let endpoints = select_endpoints(endpoint, interfaces.iter().filter(|i| accept(i)).cloned())?;
    let i = interfaces
        .iter()
        .find(|i| (i.number, i.alternate) == (endpoints.interface, endpoints.alternate))
        .ok_or_else(invalid)?;
    let in_packet_size = sizes
        .iter()
        .find(|&&(n, a, ep, _)| (n, a, Some(ep)) == (i.number, i.alternate, endpoints.input))
        .map_or(0, |item| item.3);
    let control_interface = unions
        .iter()
        .find(|&&(data, comm)| data == i.number && control.contains(&comm))
        .map(|pair| pair.1)
        .or(match control.as_slice() {
            [comm] if unions.is_empty() => Some(*comm),
            _ => None,
        });
    Ok(Layout {
        endpoints,
        in_packet_size,
        class: i.class,
        control_interface,
    })
}
