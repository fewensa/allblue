#![forbid(unsafe_code)]

mod access;
pub use access::{AccessOperation, AccessStatus};
mod activity;
mod ble_channel;
mod ble_observer;
mod gatt_types;
pub use ble_channel::{BleChannel, BleMtu, RawBleCapability};
pub use ble_observer::BleObserver;
pub use gatt_types::{ResolvedProfile, Uuid, WritePropertyMode};
#[cfg(feature = "async")]
mod async_adapter;
mod discovery_capabilities;
mod discovery_sessions;
pub use discovery_capabilities::DiscoveryCapabilities;
mod channel;
mod chunker;
mod custom_driver;
mod device;
mod driver;
mod error;
mod flow_control;
mod open_retry;
pub use open_retry::{OpenControl, OpenRetry};
mod ring_buffer;
mod state;
mod watcher;
mod write_control;
mod write_report;

pub use activity::{is_discovering, DiscoveryLease, DiscoveryStateWatcher};
#[cfg(feature = "async")]
pub use async_adapter::AsyncChannel;
pub use channel::{Channel, ChannelConfig};
pub use chunker::next_chunk;
pub use custom_driver::{CustomDriver, CustomEndpoint, DriverOwnership};
pub use device::{
    device_text, sanitize_device_text, ALLBlueDevice, BleDetail, ClassicDetail, DeviceDetail,
    NetDetail, NetProtocol, SerialDetail, Transport, UsbDetail, UsbInterfaceDescriptor,
};
pub use discovery_sessions::DiscoverySessions;
pub use driver::{spawn_worker, DiscoveryBackend, DiscoverySink, InboundSink, RawDriver};
pub use error::{Error, ErrorCode, Result};
pub use flow_control::{
    CustomFlowConfig, FlowController, FlowDecision, FlowGate, WriteMode, WritePermit,
};
pub use ring_buffer::{OverflowPolicy, RingBuffer, DEFAULT_RING_CAPACITY};
pub use state::{AtomicStateCell, ConnectionState, DisconnectKind, DisconnectReason};
pub use watcher::{
    CallbackBatch, DeviceWatcher, Packet, PacketCallback, PacketDetailCallback, PacketKind,
    PacketMetadata, PacketSource, PacketWatcher, StateWatcher, WatchHub, Watcher, WatcherOptions,
};
pub use write_control::WriteControl;
pub use write_report::{
    PreparedWrite, TrackedPacketWriter, WriteCancellation, WriteCapabilities, WriteConfirmation,
    WriteOutcome, WriteReport,
};

#[doc(hidden)]
#[cfg(any(target_env = "ohos", feature = "ohos-host"))]
pub mod ohos;
