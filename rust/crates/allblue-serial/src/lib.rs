pub mod backend;
mod config;
mod discovery;
mod driver;

pub use allblue_core::SerialDetail;
pub use config::{DataBits, Parity, SerialEndpoint, SerialFlowControl, StopBits};
pub use discovery::{
    devices, devices_with_backend, discover, discover_with_backend, DeviceFilter, SerialDeviceExt,
};
pub use driver::{
    InputLine, OutputLine, SerialBackend, SerialChannelDriver, SerialConnection, SerialPortIo,
};

#[cfg(any(target_os = "linux", target_os = "android"))]
pub use allblue_usb::backend::android_fd::duplicate_descriptor;
