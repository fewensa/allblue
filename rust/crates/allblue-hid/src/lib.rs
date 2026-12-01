//! Standalone discovery and discrete report I/O for HID devices.
#![forbid(unsafe_code)]
pub mod backend;
mod device;
mod info;
mod report_queue;
mod watcher;

pub use device::ALLBlueHidDevice;
pub use info::{ALLBlueHidInfo, HidBusType, HidError, HidErrorCode, HidReport, HidResult};
pub use watcher::{HidDeviceWatcher, HidReportWatcher, HidWatcher};
