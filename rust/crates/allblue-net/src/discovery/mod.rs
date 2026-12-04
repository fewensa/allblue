#[cfg(any(target_os = "ios", test))]
mod bonjour;
pub mod interfaces;
#[cfg(not(target_os = "ios"))]
mod mdns;
mod provider;
mod tcp_probe;
mod txt;
mod udp_probe;
pub use provider::{NetDiscoveryProvider, NetDiscoverySink};
