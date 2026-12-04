#[cfg(any(target_os = "ios", test))]
mod bonjour;
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
mod interface_kind;
pub mod interfaces;
#[cfg(not(target_os = "ios"))]
mod mdns;
mod probe_targets;
mod provider;
mod tcp_probe;
mod txt;
mod udp_probe;
pub use provider::{NetDeviceFilter, NetDiscoveryProvider, NetDiscoverySink, UdpMatch};
