#[cfg(target_os = "android")]
pub mod android_jni;
#[cfg(target_os = "android")]
pub use android_jni::{default_backend, AndroidJniBackend};
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
#[forbid(unsafe_code)]
pub mod linux_bluez;
pub mod mock;

pub use crate::driver::{BleBackend, BleConnection};
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub use linux_bluez::{default_backend, LinuxBluezBackend};
pub use mock::MockBleBackend;
#[cfg(target_os = "windows")]
pub mod windows_winrt;
#[cfg(target_os = "windows")]
pub use windows_winrt::{default_backend, WindowsWinrtBackend};
#[cfg(target_vendor = "apple")]
pub mod apple_cb;
#[cfg(target_vendor = "apple")]
pub use apple_cb::{default_backend, AppleCbBackend};

#[cfg(any(test, target_env = "ohos"))]
pub mod ohos;
#[cfg(target_env = "ohos")]
pub use ohos::default_backend;
