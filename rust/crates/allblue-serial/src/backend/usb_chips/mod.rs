#![forbid(unsafe_code)]

mod cdc_acm;
mod ch340;
mod control;
mod cp210x;
mod ftdi;

pub use cdc_acm::CdcAcm;
pub use ch340::Ch340;
pub use cp210x::Cp210x;
pub use ftdi::Ftdi;

pub use control::{UsbControl, UsbSerialChip};
