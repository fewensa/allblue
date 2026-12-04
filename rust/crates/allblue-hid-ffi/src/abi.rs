#![allow(non_camel_case_types)]
use std::ffi::{c_char, c_void};

pub type allblue_hid_status_t = i32;
pub type allblue_hid_input_sink_t = crate::custom::InputSink;

/// bind receives an owned sink. Return it once with allblue_hid_input_sink_free.
/// The vtable is copied. Its context must be thread-safe and valid until destroy.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct allblue_hid_custom_vtable_t {
    pub struct_size: u32,
    pub user_data: *mut c_void,
    pub bind: Option<extern "C" fn(*mut c_void, *mut allblue_hid_input_sink_t)>,
    pub write_output: Option<extern "C" fn(*mut c_void, u8, *const u8, usize, *mut usize) -> i32>,
    pub send_feature: Option<extern "C" fn(*mut c_void, u8, *const u8, usize) -> i32>,
    pub get_feature: Option<extern "C" fn(*mut c_void, u8, *mut u8, usize, *mut usize) -> i32>,
    pub destroy: Option<extern "C" fn(*mut c_void)>,
}
pub type allblue_hid_prepared_write_t = crate::output::PreparedHidWrite;
pub type allblue_hid_submitted_fn = Option<extern "C" fn(*mut c_void)>;

#[repr(C)]
pub struct allblue_hid_write_report_t {
    pub struct_size: u32,
    pub outcome: i32,
    pub confirmation: i32,
    pub status: allblue_hid_status_t,
    pub confirmed_bytes: usize,
    /// SIZE_MAX when the number submitted with uncertain delivery is unobservable.
    pub submitted_unknown_bytes: usize,
    pub unsubmitted_bytes: usize,
    pub observes_submission: u8,
}

pub type allblue_hid_device_t = crate::device::Device;
#[repr(C)]
pub struct allblue_hid_open_retry_t {
    pub struct_size: u32,
    pub max_attempts: u32,
    pub delay_ms: u32,
    pub timeout_ms: u32,
}
pub type allblue_hid_watcher_t = crate::watch::ReportQueue;
pub type allblue_hid_watch_report_fn = Option<extern "C" fn(u8, *const u8, usize, *mut c_void)>;
pub type allblue_hid_filter_fn =
    Option<extern "C" fn(*const allblue_hid_info_t, *mut c_void) -> u8>;
pub type allblue_hid_discover_fn = Option<extern "C" fn(*const allblue_hid_info_t, *mut c_void)>;
pub type allblue_hid_doorbell_fn = Option<extern "C" fn(*mut c_void)>;
pub type allblue_hid_discoverer_t = crate::discovery::Discovery;
pub type allblue_hid_discover_watcher_t = crate::discovery::DeviceQueue;

#[repr(C)]
pub struct allblue_hid_info_t {
    pub struct_size: u32,
    pub id: *const c_char,
    pub path: *const c_char,
    pub vid: u16,
    pub pid: u16,
    pub release_number: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub bus_type: i32,
    pub serial_number: *const c_char,
    pub manufacturer: *const c_char,
    pub product: *const c_char,
    pub max_input_report_len: usize,
    pub max_output_report_len: usize,
    pub max_feature_report_len: usize,
}
