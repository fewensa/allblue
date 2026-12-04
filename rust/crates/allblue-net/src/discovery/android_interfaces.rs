use super::{Interface, InterfaceKind};
use crate::{hotspot::android, NetworkBinding};
use std::io;

pub fn active() -> io::Result<Vec<Interface>> {
    let rows = android::interfaces().map_err(|err| {
        let kind = match err.code() {
            allblue_core::ErrorCode::Permission => io::ErrorKind::PermissionDenied,
            allblue_core::ErrorCode::Unsupported => io::ErrorKind::Unsupported,
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, err)
    })?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Android interface");
    if rows.len() % 7 != 1 {
        return Err(invalid());
    }
    rows[1..]
        .chunks_exact(7)
        .map(|row| {
            Ok(Interface {
                kind: match row[5].as_str() {
                    "wifi" => InterfaceKind::Wifi,
                    "ethernet" => InterfaceKind::Ethernet,
                    "cellular" => InterfaceKind::Cellular,
                    "loopback" => InterfaceKind::Loopback,
                    "tunnel" => InterfaceKind::Tunnel,
                    _ => InterfaceKind::Unknown,
                },
                binding: NetworkBinding {
                    interface_name: Some(row[0].clone()),
                    interface_index: Some(row[1].parse().map_err(|_| invalid())?),
                    local_ip: Some(row[2].parse().map_err(|_| invalid())?),
                    android_network_handle: if row[6].is_empty() {
                        None
                    } else {
                        Some(row[6].parse().map_err(|_| invalid())?)
                    },
                },
                prefix_len: row[3].parse().map_err(|_| invalid())?,
                broadcast: if row[4].is_empty() {
                    None
                } else {
                    Some(row[4].parse().map_err(|_| invalid())?)
                },
                gateway: None,
            })
        })
        .collect()
}
