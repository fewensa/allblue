#![forbid(unsafe_code)]

pub mod backend;
mod config;
mod discovery;
mod driver;

pub use allblue_core::UsbDetail;
pub use config::{UsbBackend, UsbEndpoint};
pub use discovery::{devices, discover, DeviceFilter, UsbDeviceExt};
pub use driver::{open_usb, UsbChannelDriver, UsbConnection, UsbTransportBackend};
