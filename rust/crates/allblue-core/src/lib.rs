#![forbid(unsafe_code)]

mod chunker;
mod device;
mod driver;
mod error;
mod flow_control;
mod ring_buffer;
mod state;
mod watcher;

pub use chunker::next_chunk;
pub use device::{
    ALLBlueDevice, BleDetail, ClassicDetail, DeviceDetail, SerialDetail, Transport, UsbDetail,
};
pub use driver::{DiscoveryBackend, DiscoverySink, InboundSink, RawDriver};
pub use error::{Error, ErrorCode, Result};
pub use flow_control::{
    CustomFlowConfig, FlowController, FlowDecision, FlowGate, WriteMode, WritePermit,
};
pub use ring_buffer::{OverflowPolicy, RingBuffer, DEFAULT_RING_CAPACITY};
pub use state::{AtomicStateCell, ConnectionState};
pub use watcher::{DeviceWatcher, StateWatcher, WatchHub, Watcher};
