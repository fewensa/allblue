mod config;
pub mod discovery;
mod driver;
pub mod hotspot;
mod process_binding;
mod socket_sys;

pub use allblue_core::{NetDetail, NetProtocol};
pub use config::*;
pub use discovery::{NetDeviceFilter, NetDiscoveryProvider, NetDiscoverySink, UdpMatch};
pub use driver::{NetInfo, TcpChannelDriver, UdpChannelDriver};
pub use hotspot::*;
pub use process_binding::ProcessNetworkBinding;

pub use discovery::interfaces::{Interface, InterfaceKind};

/// One row per IPv4 address on an up interface, including loopback.
pub fn interfaces() -> allblue_core::Result<Vec<Interface>> {
    Ok(discovery::interfaces::active()
        .map_err(socket_sys::error)?
        .into_iter()
        .filter(|link| link.binding.local_ip.is_some_and(|ip| ip.is_ipv4()))
        .collect())
}
