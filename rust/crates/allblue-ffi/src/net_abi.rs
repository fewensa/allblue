#![allow(non_camel_case_types)]
use crate::abi::Versioned;
use std::ffi::{c_char, c_void};

/// A caller-owned snapshot. Empty IP and zero port indicate an unobserved endpoint.
/// IPv6 scope IDs are reported separately from the numeric address.
#[repr(C)]
pub struct allblue_net_info_t {
    pub local_ip: [c_char; 46],
    pub remote_ip: [c_char; 46],
    pub local_port: u16,
    pub remote_port: u16,
    pub local_scope_id: u32,
    pub remote_scope_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_network_binding_t {
    pub interface_name: *const c_char,
    pub interface_index: u32,
    pub local_ip: *const c_char,
    pub network_handle: u64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_tcp_endpoint_t {
    pub struct_size: u32,
    pub host: *const c_char,
    pub port: u16,
    /// Zero selects TCP_NODELAY; set to one to enable Nagle's algorithm.
    pub enable_nagle: u8,
    pub disable_keepalive: u8,
    pub connect_timeout_ms: u32,
    pub keepalive_idle_secs: u32,
    pub keepalive_interval_secs: u32,
    pub keepalive_retries: u32,
    pub recv_buffer_size: usize,
    pub send_buffer_size: usize,
    pub bind: *const allblue_network_binding_t,
    pub read_buffer_capacity: usize,
    pub overflow_policy: usize,
    pub wifi: *const allblue_wifi_config_t,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_udp_endpoint_t {
    pub struct_size: u32,
    pub remote_host: *const c_char,
    pub remote_port: u16,
    pub local_port: u16,
    pub max_datagram_size: u16,
    pub broadcast: u8,
    pub multicast_group: *const c_char,
    pub bind: *const allblue_network_binding_t,
    pub wifi: *const allblue_wifi_config_t,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_net_candidate_t {
    pub host: *const c_char,
    pub port: u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_udp_probe_t {
    /// 0 = interface broadcast, 1 = global broadcast, 2 = multicast, 3 = unicast,
    /// 4 = directed broadcast, 5 = host sweep. For 4 and 5, host is an explicit IPv4 CIDR.
    pub target: i32,
    pub host: *const c_char,
    pub port: u16,
    pub response_port: u16,
    pub interval_ms: u32,
    pub payload: *const u8,
    pub payload_len: usize,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct allblue_udp_schedule_t {
    pub start_after_ms: u32,
    /// Required for target 5, in the range 1 through 254.
    pub max_hosts: u16,
}
pub type allblue_net_filter_fn =
    Option<extern "C" fn(*const allblue_net_detail_t, *mut c_void) -> u8>;
pub type allblue_net_finished_fn = Option<extern "C" fn(i32, *const c_char, *mut c_void)>;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_net_discovery_options_t {
    pub struct_size: u32,
    pub bind: *const allblue_network_binding_t,
    pub udp_probes: *const allblue_udp_probe_t,
    pub udp_probe_count: usize,
    pub mdns_service_types: *const *const c_char,
    pub mdns_service_count: usize,
    pub tcp_candidates: *const allblue_net_candidate_t,
    pub tcp_candidate_count: usize,
    /// Optional numeric host:port overriding the standard multicast DNS destination.
    pub mdns_destination: *const c_char,
    /// Zero deduplicates responses. Set to one to receive identical UDP beacons.
    pub repeat_responses: u8,
    /// Optional parallel array with udp_probe_count entries. Legacy probe stride stays unchanged.
    pub udp_schedules: *const allblue_udp_schedule_t,
    /// Called before on_device. Only accepted UDP probes affect stop-on-first-match.
    pub filter: allblue_net_filter_fn,
    /// Natural completion (status 0) or observed asynchronous error. Message borrowed during callback.
    pub on_finished: allblue_net_finished_fn,
    pub stop_udp_on_first_match: u8,
    /// Set when the language filters later, then call allblue_net_accept_udp after a match.
    pub defer_udp_match: u8,
}
#[repr(C)]
pub struct allblue_txt_record_t {
    pub key: *const c_char,
    pub value: *const u8,
    pub length: usize,
}
#[repr(C)]
pub struct allblue_net_detail_t {
    pub host: *const c_char,
    pub port: u16,
    /// 0 = TCP, 1 = UDP.
    pub protocol: i32,
    pub bind: allblue_network_binding_t,
    pub hostname: *const c_char,
    pub service_type: *const c_char,
    pub txt_records: *const allblue_txt_record_t,
    pub txt_count: usize,
    pub raw_probe_response: *const u8,
    pub raw_probe_length: usize,
}
pub type allblue_net_device_fn = Option<extern "C" fn(*const allblue_net_detail_t, *mut c_void)>;
#[repr(C)]
pub struct allblue_wifi_access_point_t {
    pub ssid: *const c_char,
    pub security: i32,
}
#[repr(C)]
pub struct allblue_wifi_info_t {
    pub ssid: *const c_char,
    pub prefix_len: u8,
    pub gateway_ip: *const c_char,
    pub bind: allblue_network_binding_t,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_wifi_config_t {
    pub struct_size: u32,
    pub ssid: *const c_char,
    pub match_prefix: u8,
    /// A zero-initialized configuration requests a temporary association.
    pub persistent: u8,
    /// An allblue_wifi_security_t value. Unsupported networks cannot be joined.
    pub security: i32,
    pub passphrase: *const c_char,
    pub timeout_ms: u32,
    pub cancellation: *const crate::wifi::WifiCancellation,
}
pub type allblue_wifi_scan_fn =
    Option<extern "C" fn(*const allblue_wifi_access_point_t, *mut c_void)>;
pub type allblue_wifi_info_fn = Option<extern "C" fn(*const allblue_wifi_info_t, *mut c_void)>;

// SAFETY: v1 ended at the binding pointer.
unsafe impl Versioned for allblue_tcp_endpoint_t {
    const V1_SIZE: usize = std::mem::offset_of!(Self, read_buffer_capacity);
}
// SAFETY: v1 ended at the binding pointer; absent trailing options are zero-filled.
unsafe impl Versioned for allblue_udp_endpoint_t {
    const V1_SIZE: usize = std::mem::offset_of!(Self, wifi);
}
// SAFETY: v1 ended immediately after the destination pointer. Missing fields are zero.
unsafe impl Versioned for allblue_net_discovery_options_t {
    const V1_SIZE: usize = std::mem::offset_of!(Self, repeat_responses);
}
// SAFETY: old configs ended before the optional aligned cancellation handle.
unsafe impl Versioned for allblue_wifi_config_t {
    const V1_SIZE: usize = std::mem::offset_of!(Self, cancellation);
}

#[repr(C)]
pub struct allblue_wifi_radio_t {
    pub bssid: *const c_char,
    pub rssi_dbm: i16,
    pub has_rssi: u8,
    pub band: u8,
    pub frequency_mhz: u32,
    pub seen_timestamp_ms: u64,
    pub has_timestamp: u8,
}

/// One up IPv4 interface address; multiple addresses on one interface yield multiple rows.
#[repr(C)]
pub struct allblue_net_interface_t {
    pub bind: allblue_network_binding_t,
    pub prefix_len: u8,
    /// 0 unknown, 1 Wi-Fi, 2 Ethernet, 3 cellular, 4 loopback, 5 tunnel.
    pub kind: i32,
}
pub type allblue_net_interface_fn =
    Option<extern "C" fn(*const allblue_net_interface_t, *mut c_void)>;
