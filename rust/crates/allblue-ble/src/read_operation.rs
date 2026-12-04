#[cfg(any(test, target_vendor = "apple"))]
use crate::BleReadControl;
use allblue_core::{Error, ErrorCode, Result};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Policy for attributing CoreBluetooth value callbacks while notifications are enabled.
#[derive(Clone, Debug)]
pub enum BleReadPolicy {
    /// Keep notifications enabled. A subscribed characteristic without a
    /// discriminator returns `Unsupported` before submitting the read.
    PreserveNotifications,
    /// Forward values that lack the prefix as notifications. The caller's
    /// protocol must ensure that exactly one read reply starts with this
    /// nonempty prefix and that no notification can start with it.
    MatchResponsePrefix(Vec<u8>),
}

/// A single in-flight GATT read. Dropping the handle abandons the caller's wait.
/// The backend can retain the native callback slot until the response drains.
pub struct BleReadOperation(Waiter);

enum Waiter {
    Receiver(Receiver<Result<Vec<u8>>>),
    #[cfg(any(test, target_vendor = "apple"))]
    Controlled(BleReadControl),
}

impl BleReadOperation {
    /// Construct a handle from a backend's single terminal result.
    pub fn from_receiver(receiver: Receiver<Result<Vec<u8>>>) -> Self {
        Self(Waiter::Receiver(receiver))
    }

    /// Wait for one slice. `Ok(None)` leaves the read pending, so the caller may
    /// wait again on this handle. An operation-wide expiry returns `Timeout`.
    /// Controlled reads retain their terminal result; a receiver yields it once.
    pub fn wait(&self, slice: Duration) -> Result<Option<Vec<u8>>> {
        match &self.0 {
            Waiter::Receiver(receiver) => match receiver.recv_timeout(slice) {
                Ok(result) => result.map(Some),
                Err(RecvTimeoutError::Timeout) => Ok(None),
                Err(RecvTimeoutError::Disconnected) => Err(Error::new(
                    ErrorCode::Disconnected,
                    "GATT read result is no longer available",
                )),
            },
            #[cfg(any(test, target_vendor = "apple"))]
            Waiter::Controlled(control) => control.wait(slice),
        }
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub(crate) fn controlled(control: BleReadControl) -> Self {
        Self(Waiter::Controlled(control))
    }
}

#[cfg(any(test, target_vendor = "apple"))]
impl Drop for BleReadOperation {
    fn drop(&mut self) {
        if let Waiter::Controlled(control) = &self.0 {
            control.cancel();
        }
    }
}
