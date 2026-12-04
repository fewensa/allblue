//! Standalone discovery and discrete report I/O for HID devices.
#![forbid(unsafe_code)]
pub mod backend;
mod device;
mod discovery;
pub use discovery::HidDiscoveryStateWatcher;
mod info;
mod open_control;
mod output;
pub use output::{
    HidOutputCapabilities, HidOutputControl, HidPreparedWrite, HidWriteConfirmation, HidWriteReport,
};
mod report_queue;
mod watcher;

pub use backend::custom::HidInputSink;
pub use device::{ALLBlueHidDevice, Transport as HidTransport};
pub use info::{ALLBlueHidInfo, HidBusType, HidError, HidErrorCode, HidReport, HidResult};
pub use open_control::{HidOpenControl, OpenRetry};
pub use watcher::{HidDeviceWatcher, HidReportWatcher, HidResultStream, HidWatcher};
