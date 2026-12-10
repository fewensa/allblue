use allblue_core::NetDetail;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub struct NetworkBinding {
    pub interface_name: Option<String>,
    pub interface_index: Option<u32>,
    pub local_ip: Option<IpAddr>,
    /// Android network handle or OHOS netId. The original field name is kept for compatibility.
    pub android_network_handle: Option<u64>,
}
impl NetworkBinding {
    pub fn from_detail(n: &NetDetail) -> Option<Self> {
        let bind = Self {
            interface_name: n.interface_name.clone(),
            interface_index: n.interface_index,
            android_network_handle: n.network_handle,
            local_ip: None,
        };
        (bind != Self::default()).then_some(bind)
    }
}
#[derive(Debug, Clone)]
pub struct TcpKeepalive {
    pub idle: Duration,
    pub interval: Duration,
    pub retries: u32,
}
impl Default for TcpKeepalive {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(10),
            interval: Duration::from_secs(3),
            retries: 3,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TcpEndpoint {
    pub host: String,
    pub port: u16,
    pub connect_timeout: Duration,
    pub bind: Option<NetworkBinding>,
    pub wifi: Option<crate::WifiHotspotConfig>,
    pub nodelay: bool,
    pub keepalive: Option<TcpKeepalive>,
    pub recv_buffer_size: Option<usize>,
    pub send_buffer_size: Option<usize>,
    pub read_buffer_capacity: Option<usize>,
    pub overflow_policy: allblue_core::OverflowPolicy,
}
impl TcpEndpoint {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
            connect_timeout: Duration::from_secs(5),
            bind: None,
            wifi: None,
            nodelay: true,
            keepalive: Some(TcpKeepalive::default()),
            recv_buffer_size: None,
            send_buffer_size: None,
            read_buffer_capacity: None,
            overflow_policy: allblue_core::OverflowPolicy::Block,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UdpEndpoint {
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: Option<u16>,
    pub bind: Option<NetworkBinding>,
    pub wifi: Option<crate::WifiHotspotConfig>,
    pub broadcast: bool,
    pub multicast_group: Option<String>,
    pub max_datagram_size: u16,
}
impl UdpEndpoint {
    pub fn listen(port: u16) -> Self {
        let mut ep = Self::new("", 0);
        ep.local_port = Some(port);
        ep
    }
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            remote_host: host.into(),
            remote_port: port,
            local_port: None,
            bind: None,
            wifi: None,
            broadcast: false,
            multicast_group: None,
            max_datagram_size: 1472,
        }
    }
}

#[derive(Clone, Debug)]
pub enum UdpProbeTarget {
    SubnetBroadcast,
    GlobalBroadcast,
    DirectedBroadcast(String),
    HostSweep { cidr: String, max_hosts: u16 },
    Multicast(String),
    Unicast(String),
}
#[derive(Clone, Debug)]
pub struct UdpProbeSpec {
    pub port: u16,
    pub payload: Vec<u8>,
    pub target: UdpProbeTarget,
    pub start_after: Duration,
    pub interval: Duration,
    /// Local UDP reply port. Probes on the same interface share a nonzero port.
    pub response_port: Option<u16>,
}
#[derive(Clone, Debug)]
pub struct NetDiscoveryConfig {
    pub bind: Option<NetworkBinding>,
    pub deduplicate_responses: bool,
    pub stop_udp_on_first_match: bool,
    pub udp_probes: Vec<UdpProbeSpec>,
    pub mdns_service_types: Vec<String>,
    /// Override the standard link-local DNS-SD destination for a private responder.
    pub mdns_destination: Option<SocketAddr>,
    pub tcp_candidates: Vec<(String, u16)>,
}

impl Default for NetDiscoveryConfig {
    fn default() -> Self {
        Self {
            bind: None,
            deduplicate_responses: true,
            stop_udp_on_first_match: false,
            udp_probes: Vec::new(),
            mdns_service_types: Vec::new(),
            mdns_destination: None,
            tcp_candidates: Vec::new(),
        }
    }
}
