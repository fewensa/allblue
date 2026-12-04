use crate::BleObserver;
use allblue_core::Result;
use std::time::Duration;

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BleAdapterState {
    Unknown,
    On,
    Off,
    Unauthorized,
    Unsupported,
}
pub fn adapter_state() -> Result<BleAdapterState> {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    ))]
    {
        use crate::BleBackend;
        crate::backend::default_backend().adapter_state()
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    )))]
    {
        Ok(BleAdapterState::Unsupported)
    }
}
pub fn watch_adapter_state() -> Result<BleObserver<BleAdapterState>> {
    BleObserver::new(Duration::from_millis(500), adapter_state)
}
