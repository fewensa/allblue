#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
pub mod android_fd;
#[cfg(any(target_os = "android", test))]
mod android_grant_control;
#[cfg(target_os = "android")]
pub mod android_host;
pub mod libusb_compat;
pub mod mock;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    windows
))]
pub mod nusb_native;

pub use crate::driver::{UsbConnection, UsbTransportBackend};
pub use libusb_compat::LibusbBackend;
pub use mock::MockUsbBackend;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    windows
))]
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

#[cfg(any(test, target_env = "ohos"))]
pub mod ohos;
