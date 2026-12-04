//! Layouts shared with C. Integer selectors are checked before entering the core.
#![allow(non_camel_case_types)]
use std::ffi::{c_char, c_void};

/// cbindgen:no-export
pub type allblue_status_t = i32;
pub type allblue_flow_parse_fn =
    Option<extern "C" fn(*const u8, usize, *mut i32, *mut i32, *mut c_void)>;
pub type allblue_watch_data_fn = Option<extern "C" fn(*const u8, usize, *mut c_void)>;
pub type allblue_watch_state_fn = Option<extern "C" fn(i32, *mut c_void)>;
pub type allblue_doorbell_fn = Option<extern "C" fn(*mut c_void)>;
pub type allblue_device_filter_fn =
    Option<extern "C" fn(*const allblue_device_t, *mut c_void) -> u8>;
pub type allblue_discover_fn = Option<extern "C" fn(*const allblue_device_t, *mut c_void)>;

pub type allblue_write_submitted_fn = Option<extern "C" fn(*mut c_void)>;
#[repr(C)]
pub struct allblue_write_report_t {
    pub struct_size: u32,
    pub outcome: i32,
    pub confirmation: i32,
    pub status: allblue_status_t,
    pub confirmed_bytes: usize,
    /// SIZE_MAX when unobservable.
    pub submitted_unknown_bytes: usize,
    /// Suffix known never to have been submitted.
    pub unsubmitted_bytes: usize,
    pub observes_submission: u8,
}

/// Owned by the custom driver after on_bind_sink. Release once with allblue_custom_sink_free.
#[repr(C)]
pub struct allblue_custom_sink {
    pub struct_size: u32,
}

pub type allblue_custom_sink_t = allblue_custom_sink;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_custom_flow_t {
    pub struct_size: u32,
    pub initial_credits: u32,
    pub initial_mtu: u32,
    pub parse_fn: allblue_flow_parse_fn,
    pub user_data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_ble_open_opts_t {
    pub struct_size: u32,
    pub device_id: *const c_char,
    pub profile: i32,
    pub service_uuid: *const c_char,
    pub write_uuid: *const c_char,
    pub notify_uuid: *const c_char,
    pub flow_uuid: *const c_char,
    pub write_with_response: i32,
    pub write_mode: i32,
    pub override_chunk_size: usize,
    pub custom_flow: *const allblue_custom_flow_t,
    pub connect_timeout_ms: u32,
    pub ring_capacity: usize,
    pub preferred_mtu: u16,
    pub ivt_fallback_on_credit_timeout: u8,
    pub write_stall_timeout_ms: u32,
    pub service_selection_order: usize,
    pub profile_candidates: *const allblue_ble_profile_candidate_t,
    pub profile_candidate_count: usize,
    pub inter_chunk_delay_ms: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_ble_uuid_match_t {
    pub kind: i32,
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_ble_profile_candidate_t {
    pub service: allblue_ble_uuid_match_t,
    pub write: allblue_ble_uuid_match_t,
    pub notify: allblue_ble_uuid_match_t,
    pub flow: allblue_ble_uuid_match_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_classic_open_opts_t {
    pub struct_size: u32,
    pub device_id: *const c_char,
    pub spp_uuid: *const c_char,
    pub mfi_protocol: *const c_char,
    pub secure: u8,
    pub connect_timeout_ms: u32,
    pub ring_capacity: usize,
    pub rfcomm_channel: u8,
    pub overflow_policy: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_usb_open_opts_t {
    pub struct_size: u32,
    pub vid: u16,
    pub pid: u16,
    pub serial_number: *const c_char,
    pub interface_number: i32,
    pub in_endpoint: i32,
    pub out_endpoint: i32,
    pub backend: i32,
    pub android_fd: i32,
    pub open_timeout_ms: u32,
    pub ring_capacity: usize,
    pub device_id: *const c_char,
    pub has_configuration_value: u8,
    pub configuration_value: u8,
    pub has_alternate_setting: u8,
    pub alternate_setting: u8,
    /// Zero uses the backend default, positive enables detach, negative disables it.
    pub detach_kernel_driver: i8,
    pub zero_length_in_policy: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_serial_open_opts_t {
    pub struct_size: u32,
    pub path: *const c_char,
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: u8,
    pub stop_bits: u8,
    pub flow_control: u8,
    pub android_fd: i32,
    pub vid: u16,
    pub pid: u16,
    pub ring_capacity: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_custom_driver_vtable_t {
    pub struct_size: u32,
    pub driver_ctx: *mut c_void,
    pub on_bind_sink: Option<extern "C" fn(*mut c_void, *mut allblue_custom_sink_t)>,
    pub max_packet_size: Option<extern "C" fn(*mut c_void) -> usize>,
    pub is_write_ready: Option<extern "C" fn(*mut c_void) -> u8>,
    pub write_packet:
        Option<extern "C" fn(*mut c_void, *const u8, usize, *mut usize) -> allblue_status_t>,
    pub close: Option<extern "C" fn(*mut c_void) -> allblue_status_t>,
    pub destroy: Option<extern "C" fn(*mut c_void)>,
}

/// The context and its two callbacks are borrowed during one write_packet call.
#[repr(C)]
pub struct allblue_custom_write_t {
    pub struct_size: u32,
    pub context: *mut c_void,
    pub is_cancelled: Option<extern "C" fn(*mut c_void) -> u8>,
    pub submitted: Option<extern "C" fn(*mut c_void)>,
}

pub type allblue_custom_packet_write_fn = extern "C" fn(
    *mut c_void,
    *const u8,
    usize,
    *const allblue_custom_write_t,
    *mut usize,
    *mut u8,
) -> allblue_status_t;

/// Optional GATT operations on an external connection. All callbacks borrow
/// driver_ctx. read_value receives canonical UUIDs (service may be NULL) and
/// a 512-byte ATT value buffer; write the length only after one successful read.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_custom_gatt_t {
    pub struct_size: u32,
    pub observes_mtu: u8,
    pub profile_info:
        Option<extern "C" fn(*mut c_void, *mut allblue_ble_profile_info_t) -> allblue_status_t>,
    pub read_value: Option<
        extern "C" fn(
            *mut c_void,
            *const c_char,
            *const c_char,
            u32,
            *mut u8,
            usize,
            *mut usize,
        ) -> allblue_status_t,
    >,
    pub mtu: Option<extern "C" fn(*mut c_void, u32, *mut allblue_ble_mtu_t) -> allblue_status_t>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_custom_driver_v2_t {
    pub struct_size: u32,
    pub driver_ctx: *mut c_void,
    pub framing: i32,
    pub confirmation: i32,
    pub observes_submission: u8,
    pub attach: Option<extern "C" fn(*mut c_void, *mut allblue_custom_sink_t) -> allblue_status_t>,
    pub detach: Option<extern "C" fn(*mut c_void, *mut allblue_custom_sink_t)>,
    pub max_packet_size: Option<extern "C" fn(*mut c_void) -> usize>,
    pub is_write_ready: Option<extern "C" fn(*mut c_void) -> u8>,
    pub write_packet: Option<
        extern "C" fn(
            *mut c_void,
            *const u8,
            usize,
            *const allblue_custom_write_t,
            *mut usize,
            *mut u8,
        ) -> allblue_status_t,
    >,
    pub close: Option<extern "C" fn(*mut c_void) -> allblue_status_t>,
    pub destroy: Option<extern "C" fn(*mut c_void)>,
    /// NULL for an ordinary byte driver. Both tables are copied before attach.
    pub gatt: *const allblue_custom_gatt_t,
}

#[repr(C)]
pub struct allblue_device_t {
    pub struct_size: u32,
    pub id: *const c_char,
    pub name: *const c_char,
    pub transport: i32,
    pub rssi: i16,
    pub connectable: u8,
    pub paired: u8,
    pub vid: u16,
    pub pid: u16,
    pub interface_number: i32,
    pub serial_number: *const c_char,
    pub path: *const c_char,
    pub manufacturer_data: *const u8,
    pub manufacturer_data_len: usize,
    pub manufacturer_company_id: u16,
    pub service_uuids: *const *const c_char,
    pub service_uuids_len: usize,
}

pub type allblue_packet_watcher_t =
    Option<extern "C" fn(*const u8, usize, *const c_char, *const c_char, *mut c_void)>;

pub type allblue_prepared_write_t = crate::channel::PreparedWriteHandle;

pub type allblue_channel_t = crate::channel::ChannelHandle;

pub type allblue_watcher_t = crate::watch::WatcherHandle;

pub type allblue_discoverer_t = crate::discovery::Discoverer;

pub type allblue_discover_watcher_t = crate::discovery::DiscoverWatcher;

/// # Safety
/// Implement only for repr(C) layouts beginning with struct_size whose optional
/// trailing fields accept zero. V1_SIZE must stay fixed when fields are appended.
pub(crate) unsafe trait Versioned: Copy {
    const V1_SIZE: usize;
}
macro_rules! v1_layout {
    ($ty:ty, $last:ident, $field_ty:ty) => {
        // SAFETY: all v1 fields are C integers, pointers or nullable callbacks.
        // Each v1 layout has pointer alignment and ends at the named field.
        unsafe impl Versioned for $ty {
            const V1_SIZE: usize = (std::mem::offset_of!($ty, $last) + size_of::<$field_ty>())
                .next_multiple_of(align_of::<*const ()>());
        }
    };
}
v1_layout!(
    allblue_custom_gatt_t,
    mtu,
    Option<extern "C" fn(*mut c_void, u32, *mut allblue_ble_mtu_t) -> i32>
);
v1_layout!(allblue_ble_open_opts_t, ring_capacity, usize);
v1_layout!(allblue_classic_open_opts_t, ring_capacity, usize);
v1_layout!(allblue_usb_open_opts_t, ring_capacity, usize);
v1_layout!(allblue_serial_open_opts_t, ring_capacity, usize);
v1_layout!(
    allblue_custom_driver_v2_t,
    destroy,
    Option<extern "C" fn(*mut c_void)>
);
v1_layout!(allblue_custom_flow_t, user_data, *mut c_void);
v1_layout!(
    allblue_custom_driver_vtable_t,
    destroy,
    Option<extern "C" fn(*mut c_void)>
);

pub type allblue_usb_hotplug_t = crate::usb_hotplug::UsbHotplugHandle;

#[repr(C)]
pub struct allblue_usb_interface_t {
    pub number: u8,
    pub alternate_setting: u8,
    pub class_code: u8,
    pub subclass_code: u8,
    pub protocol_code: u8,
    pub endpoint_count: u8,
}

pub type allblue_ble_observer_t = crate::ble_capability::Observer;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_ble_mtu_t {
    pub att_mtu: u32,
    pub max_write_payload: u32,
    pub peer_limit: u32,
    pub effective_payload: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct allblue_ble_profile_info_t {
    pub service_uuid: [c_char; 37],
    pub write_uuid: [c_char; 37],
    pub notify_uuid: [c_char; 37],
    pub flow_uuid: [c_char; 37],
    pub write_with_response: i32,
    pub write_mode: i32,
}

#[repr(C)]
pub struct allblue_ble_metadata_t {
    pub local_name: *const c_char,
    pub has_tx_power_level: u8,
    pub tx_power_level: i16,
    pub service_data_count: usize,
}

#[repr(C)]
pub struct allblue_ble_advertisement_t {
    pub metadata: allblue_ble_metadata_t,
    pub address: *const c_char,
    pub manufacturer_record_count: usize,
}

#[repr(C)]
pub struct allblue_ble_manufacturer_record_t {
    pub company_id: u16,
    pub data: *const u8,
    pub data_len: usize,
}

#[repr(C)]
pub struct allblue_ble_service_data_t {
    pub uuid: *const c_char,
    pub uuid_len: usize,
    pub data: *const u8,
    pub data_len: usize,
}

#[repr(C)]
pub struct allblue_packet_detail_t {
    pub data: *const u8,
    pub length: usize,
    pub kind: u8,
    pub service_uuid: *const c_char,
    pub characteristic_uuid: *const c_char,
    pub remote_ip: *const c_char,
    pub remote_port: u16,
    pub source: *const c_char,
}
pub type allblue_packet_detail_fn =
    Option<extern "C" fn(*const allblue_packet_detail_t, *mut c_void)>;
