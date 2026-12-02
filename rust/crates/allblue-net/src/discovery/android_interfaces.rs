use super::Interface;
use crate::{hotspot::android, NetworkBinding};
use std::io;

pub fn active() -> io::Result<Vec<Interface>> {
    let rows = android::interfaces().map_err(io::Error::other)?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Android interface");
    rows[1..]
        .chunks_exact(5)
        .map(|row| {
            Ok(Interface {
                binding: NetworkBinding {
                    interface_name: Some(row[0].clone()),
                    interface_index: Some(row[1].parse().map_err(|_| invalid())?),
                    local_ip: Some(row[2].parse().map_err(|_| invalid())?),
                    android_network_handle: None,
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
