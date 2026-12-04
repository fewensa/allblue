#![deny(unsafe_code)]
#![cfg_attr(
    not(any(target_vendor = "apple", target_os = "android")),
    forbid(unsafe_code)
)]

pub mod backend;
#[cfg(any(windows, target_vendor = "apple"))]
#[path = "backend/write_interrupt.rs"]
mod write_interrupt;
pub use allblue_core::{BleChannel, BleMtu, BleObserver};
mod capability;
pub use capability::{adapter_state, watch_adapter_state, BleAdapterState};
mod candidates;
pub use candidates::{BleProfileCandidate, BleUuidMatch};
pub mod config;
pub mod discovery;
pub mod driver;
pub mod mac_parser;
pub mod profile_resolver;
mod read_control;
mod read_operation;
#[cfg(test)]
mod read_operation_tests;

pub use allblue_core::{BleDetail, WriteControl};
pub use config::{
    BleEndpoint, BleProfile, BleServiceSelectionOrder, BleWriteRequest, CustomProfile, Uuid,
    WritePropertyMode,
};
pub use discovery::{devices, discover, Advertisement, BleDeviceExt, DeviceFilter, ScanSink};
pub use driver::{BleBackend, BleChannelDriver, BleConnection, NotificationHandler};
pub use mac_parser::{MacAddress, MacExtractor};
pub use profile_resolver::{
    resolve_gatt_profile, Characteristic, DiscoveredService, ResolvedProfile,
};
pub use read_control::{BleReadControl, BleReadMatcher};
pub use read_operation::{BleReadOperation, BleReadPolicy};
