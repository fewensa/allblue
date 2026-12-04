#[cfg(target_os = "android")]
pub mod android_jni;
#[cfg(any(target_vendor = "apple", test))]
pub mod apple_ea;
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
pub use linux_bluez::LinuxBluez as NativeBackend;
#[cfg(windows)]
pub use windows_rfcomm::WindowsRfcomm as NativeBackend;

#[cfg(target_vendor = "apple")]
pub use apple_ea::AppleClassic as NativeBackend;

#[cfg(test)]
#[path = "../../tests/unit/apple.rs"]
mod apple_tests;
