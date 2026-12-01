#[cfg(target_os = "linux")]
pub mod linux_bluez;
pub mod mock;

pub use crate::driver::{BleBackend, BleConnection};
#[cfg(target_os = "linux")]
pub use linux_bluez::{default_backend, LinuxBluezBackend};
pub use mock::MockBleBackend;
