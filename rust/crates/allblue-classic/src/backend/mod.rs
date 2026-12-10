#[cfg(target_os = "android")]
pub mod android_jni;
#[cfg(any(target_vendor = "apple", test))]
pub mod apple_ea;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod linux_bluez;
#[cfg(any(target_os = "macos", test))]
pub mod macos_iobt;
pub mod mock;
#[cfg(any(windows, test))]
mod windows_discovery;
#[cfg(windows)]
pub mod windows_rfcomm;

#[cfg(target_os = "android")]
pub use android_jni::AndroidClassic as NativeBackend;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub use linux_bluez::LinuxBluez as NativeBackend;
#[cfg(windows)]
pub use windows_rfcomm::WindowsRfcomm as NativeBackend;

#[cfg(target_vendor = "apple")]
pub use apple_ea::AppleClassic as NativeBackend;

#[cfg(test)]
#[path = "../../tests/unit/apple.rs"]
mod apple_tests;

#[cfg(any(test, target_env = "ohos"))]
pub mod ohos;
#[cfg(target_env = "ohos")]
pub use ohos::OhosClassic as NativeBackend;
