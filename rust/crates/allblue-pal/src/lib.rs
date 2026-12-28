//! Ownership and interruptible I/O primitives for native transports.
#![allow(unsafe_code)]

#[cfg(any(
    target_os = "android",
    all(
        test,
        all(target_os = "linux", not(target_env = "ohos")),
        feature = "jni"
    )
))]
pub mod android_access;
#[cfg(target_os = "macos")]
pub mod apple;
#[cfg(any(target_os = "ios", target_os = "macos"))]
pub mod apple_local_network;
#[cfg(all(target_os = "linux", not(target_env = "ohos"), feature = "dbus"))]
pub mod bluez;
pub mod dart;
mod error;
#[cfg(any(windows, target_os = "macos"))]
pub mod hid;
pub use error::PalError;

#[cfg(any(target_os = "android", feature = "jni"))]
pub mod jni_ext;
#[cfg(target_vendor = "apple")]
pub mod objc_ext;
#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

#[cfg(any(target_env = "ohos", feature = "ohos-host"))]
pub mod ohos;
