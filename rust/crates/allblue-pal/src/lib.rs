//! Ownership and interruptible I/O primitives for native transports.
#![allow(unsafe_code)]

mod error;
pub use error::PalError;

#[cfg(any(target_os = "android", feature = "jni"))]
pub mod jni_ext;
#[cfg(target_vendor = "apple")]
pub mod objc_ext;
#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;
