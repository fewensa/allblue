#![forbid(unsafe_code)]

mod device;
mod driver;
mod error;
mod ring_buffer;
mod state;

pub use device::{
    ALLBlueDevice, BleDetail, ClassicDetail, DeviceDetail, SerialDetail, Transport, UsbDetail,
};
pub use driver::{DiscoveryBackend, DiscoverySink, InboundSink, RawDriver};
pub use error::{Error, ErrorCode, Result};
pub use ring_buffer::{OverflowPolicy, RingBuffer, DEFAULT_RING_CAPACITY};
pub use state::{AtomicStateCell, ConnectionState};
