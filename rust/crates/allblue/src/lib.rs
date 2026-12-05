#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
//! Native byte-stream channels for Bluetooth, USB, and serial devices.

mod access;
#[cfg(feature = "async")]
mod async_channel;
#[cfg(feature = "ble")]
pub mod ble;
#[cfg(feature = "classic")]
pub mod classic;
pub use access::{AccessOperation, AccessRequest, AccessResult, AccessStatus, OpenOptions};
mod client;
mod discovery;
mod discovery_state;
pub use discovery_state::DiscoveryStateWatcher;
mod endpoint;
mod io_adapter;
mod native;
mod open_control;
pub use allblue_core::{OpenControl, OpenRetry};
#[cfg(feature = "net")]
mod net_info;
#[cfg(feature = "net")]
pub use allblue_net as net;
#[cfg(feature = "serial")]
pub mod serial;
#[cfg(feature = "usb")]
pub mod usb;

pub use allblue_core::{
    ALLBlueDevice, BleDetail, ChannelConfig, ClassicDetail, ConnectionState, CustomFlowConfig,
    DeviceDetail, DisconnectKind, DisconnectReason, Error, ErrorCode, FlowController, FlowDecision,
    InboundSink, NetDetail, NetProtocol, OverflowPolicy, Packet, PacketKind, PacketSource,
    PacketWatcher, RawDriver, Result, SerialDetail, StateWatcher, Transport, UsbDetail,
    UsbInterfaceDescriptor, Watcher, WatcherOptions, WriteMode,
};
pub use allblue_core::{
    BleChannel, BleMtu, BleObserver, CustomDriver, CustomEndpoint, DriverOwnership,
    RawBleCapability, ResolvedProfile, Uuid, WritePropertyMode,
};
pub use allblue_core::{
    WriteCancellation, WriteCapabilities, WriteConfirmation, WriteOutcome, WriteReport,
};
#[cfg(feature = "async")]
pub use async_channel::AsyncBleChannel;
#[cfg(feature = "async")]
pub use async_channel::{AsyncChannel, OpenFuture};
pub use client::{ALLBlue, Channel};
pub use discovery::{DeviceFilter, DeviceWatcher, DiscoveryRequest};
pub use endpoint::{ALLBlueDeviceExt, Endpoint};
pub use io_adapter::{StdIoBuilder, StdIoChannel};

/// Idiomatic spelling of the SDK entrypoint.
pub type AllBlue = ALLBlue;

/// Public name for a synchronous byte-stream channel.
pub type ALLBlueChannel = Channel;

/// Public name for an asynchronous byte-stream channel.
#[cfg(feature = "async")]
pub type AsyncALLBlueChannel = AsyncChannel;

mod transport_capabilities;
pub use transport_capabilities::{
    check_transport, supported_transports, supports_transport, TRANSPORT_MASK,
};
