//! Open retry shared by the standalone HID and channel SDKs.
#![forbid(unsafe_code)]

mod retry;

pub use retry::{OpenError, OpenRetry, RetryControl};
