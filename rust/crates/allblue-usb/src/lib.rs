pub mod backend;
mod config;
mod discovery;
mod driver;

pub use allblue_core::{UsbDetail, UsbInterfaceDescriptor};
pub use config::{UsbBackend, UsbEndpoint, ZeroLengthInPolicy};
pub use discovery::{devices, discover, start_scan, DeviceFilter, UsbDeviceExt};
pub use driver::{open_usb, UsbChannelDriver, UsbConnection, UsbTransportBackend};

mod hotplug;
pub use hotplug::{watch_hotplug, UsbHotplugEvent, UsbHotplugKind, UsbHotplugWatcher};
