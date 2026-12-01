#[cfg(target_os = "linux")]
pub mod linux_bluez;
pub mod mock;
#[cfg(windows)]
pub mod windows_rfcomm;

#[cfg(target_os = "linux")]
pub use linux_bluez::LinuxBluez as NativeBackend;
#[cfg(windows)]
pub use windows_rfcomm::WindowsRfcomm as NativeBackend;
