//! Standalone C bindings for discrete HID reports.
mod abi;
mod activity;
mod boundary;
mod custom;
mod dart;
mod device;
mod discovery;
mod info;
mod open_control;
mod output;
mod pump;
mod watch;

#[cfg(any(test, target_env = "ohos"))]
mod ohos;
