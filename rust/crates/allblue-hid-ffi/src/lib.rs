//! Standalone C bindings for discrete HID reports.
mod abi;
mod boundary;
mod custom;
mod device;
mod discovery;
mod info;
mod pump;
mod watch;

#[cfg(all(target_vendor = "apple", not(panic = "unwind")))]
mod personality;
