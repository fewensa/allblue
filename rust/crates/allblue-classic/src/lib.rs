pub mod access;
pub mod accessory;
pub mod backend;
pub mod config;
pub mod discovery;
pub mod driver;

pub use allblue_core::ClassicDetail;
pub use config::{ClassicEndpoint, SPP_STANDARD_UUID};
pub use discovery::{
    devices, discover, discover_with_options, ClassicDevice, ClassicDeviceExt,
    ClassicDiscoveryOptions, DeviceFilter,
};
pub use driver::{ClassicBackend, ClassicChannelDriver, ClassicConnection};
pub use uuid::Uuid;
