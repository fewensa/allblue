#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod android_fd;
#[cfg(any(target_os = "android", test))]
mod android_grant_control;
#[cfg(target_os = "android")]
pub mod android_host;
pub mod libusb_compat;
pub mod mock;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod nusb_native;

pub use crate::driver::{UsbConnection, UsbTransportBackend};
pub use libusb_compat::LibusbBackend;
pub use mock::MockUsbBackend;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use nusb_native::NativeUsbBackend;

pub use crate::config::{select_endpoints, BulkEndpoints, UsbInterface};

#[cfg(any(windows, test))]
mod windows_auto;
#[cfg(any(windows, test))]
mod windows_usbprint;
#[cfg(windows)]
pub use windows_auto::WindowsAutoBackend;
#[cfg(windows)]
pub use windows_usbprint::WindowsUsbPrintDriver;
