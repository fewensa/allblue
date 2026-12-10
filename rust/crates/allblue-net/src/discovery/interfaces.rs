use crate::NetworkBinding;
#[cfg(not(any(target_os = "android", target_env = "ohos")))]
use std::io;
use std::net::{IpAddr, Ipv4Addr};

/// Link technology reported by the host. Unknown when identity is unavailable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum InterfaceKind {
    Unknown,
    Wifi,
    Ethernet,
    Cellular,
    Loopback,
    Tunnel,
}

#[derive(Clone, Debug)]
pub struct Interface {
    pub binding: NetworkBinding,
    pub kind: InterfaceKind,
    pub prefix_len: u8,
    pub broadcast: Option<Ipv4Addr>,
    pub gateway: Option<IpAddr>,
}
impl Interface {
    pub(crate) fn matches(&self, b: &NetworkBinding) -> bool {
        b.android_network_handle
            .is_none_or(|h| self.binding.android_network_handle == Some(h))
            && b.interface_index
                .is_none_or(|i| self.binding.interface_index == Some(i))
            && b.interface_name
                .as_ref()
                .is_none_or(|s| self.binding.interface_name.as_ref() == Some(s))
            && b.local_ip
                .is_none_or(|ip| self.binding.local_ip == Some(ip))
    }
}

/// One row per IPv4 address on an up interface, including loopback.
pub fn interfaces() -> allblue_core::Result<Vec<Interface>> {
    Ok(active()
        .map_err(crate::socket_sys::error)?
        .into_iter()
        .filter(|link| link.binding.local_ip.is_some_and(|ip| ip.is_ipv4()))
        .collect())
}

#[cfg(not(any(target_os = "android", target_env = "ohos")))]
pub(crate) fn selected(b: &NetworkBinding, v4: bool) -> io::Result<Interface> {
    active()?
        .into_iter()
        .find(|i| i.matches(b) && i.binding.local_ip.is_some_and(|ip| ip.is_ipv4() == v4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No address on requested interface"))
}
#[cfg(not(target_os = "android"))]
fn broadcast(ip: IpAddr, prefix: u8) -> Option<Ipv4Addr> {
    match ip {
        IpAddr::V4(v) if prefix < 31 => {
            Some((u32::from(v) | (u32::MAX.checked_shr(prefix.into()).unwrap_or(0))).into())
        }
        _ => None,
    }
}
#[cfg(target_os = "android")]
#[path = "android_interfaces.rs"]
mod platform;
#[cfg(all(unix, not(target_os = "android")))]
#[path = "unix_interfaces.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows_interfaces.rs"]
mod platform;
pub use platform::active;
#[cfg(target_os = "linux")]
#[path = "linux_routes.rs"]
pub(crate) mod routes;
#[cfg(target_vendor = "apple")]
#[path = "apple_routes.rs"]
pub(crate) mod routes;
