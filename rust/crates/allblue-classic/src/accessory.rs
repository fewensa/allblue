//! Preparation and live attachment events for ExternalAccessory protocols.
#[cfg(any(test, target_vendor = "apple"))]
use allblue_core::DiscoveryBackend;
use allblue_core::{ALLBlueDevice, Error, ErrorCode, Result};
#[cfg(any(test, target_vendor = "apple"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Mutex,
};
use std::time::Duration;

/// An attachment or removal, with the connection ID and advertised MFi protocols.
#[derive(Clone, Debug)]
pub struct AccessoryEvent {
    pub attached: bool,
    pub device: ALLBlueDevice,
}

/// Present the system picker. Call from a background thread while the app's UI loop runs.
/// On success refresh the list of connected accessories and select by connection ID.
pub fn show_accessory_picker() -> Result<()> {
    show_accessory_picker_with_timeout(Duration::from_secs(60))
}

/// Present the picker with an explicit total deadline.
pub fn show_accessory_picker_with_timeout(timeout: Duration) -> Result<()> {
    if timeout.is_zero() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Picker timeout must be positive",
        ));
    }
    #[cfg(target_os = "ios")]
    return crate::backend::apple_ea::picker::show(timeout);
    #[cfg(not(target_os = "ios"))]
    Err(Error::new(
        ErrorCode::Unsupported,
        "This host has no ExternalAccessory Bluetooth picker",
    ))
}

/// Observe subsequent attach and detach notifications. For the initial list, query
/// Classic devices after registering. Stop or drop the watcher to remove its observer.
pub fn watch_accessories() -> Result<AccessoryWatcher> {
    #[cfg(target_vendor = "apple")]
    {
        let (send, receive) = mpsc::channel();
        let observer = crate::backend::apple_ea::observe_accessories(send.clone())?;
        Ok(AccessoryWatcher {
            observer,
            wake: send,
            receive: Mutex::new(receive),
            stopped: false.into(),
        })
    }
    #[cfg(not(target_vendor = "apple"))]
    Err(Error::new(
        ErrorCode::Unsupported,
        "This host has no ExternalAccessory notification center",
    ))
}

#[cfg(any(test, target_vendor = "apple"))]
pub struct AccessoryWatcher {
    observer: Box<dyn DiscoveryBackend>,
    receive: Mutex<mpsc::Receiver<Option<AccessoryEvent>>>,
    wake: mpsc::Sender<Option<AccessoryEvent>>,
    stopped: AtomicBool,
}

// Only ExternalAccessory can create a watcher. Keep the public handle type on
// other hosts without linking their unreachable queue and registration code.
#[cfg(not(any(test, target_vendor = "apple")))]
pub struct AccessoryWatcher(std::convert::Infallible);

impl AccessoryWatcher {
    /// Returns None when stopped, or when polling an empty queue.
    #[cfg(any(test, target_vendor = "apple"))]
    pub fn next(&self, wait: bool) -> Option<AccessoryEvent> {
        let receive = self.receive.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let event = if wait {
            receive.recv().ok()
        } else {
            receive.try_recv().ok()
        };
        event
            .flatten()
            .filter(|_| !self.stopped.load(Ordering::Acquire))
    }

    #[cfg(not(any(test, target_vendor = "apple")))]
    pub fn next(&self, _wait: bool) -> Option<AccessoryEvent> {
        match self.0 {}
    }

    #[cfg(any(test, target_vendor = "apple"))]
    pub fn stop(&self) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            let _ = self.wake.send(None);
        }
        self.observer.stop();
    }

    #[cfg(not(any(test, target_vendor = "apple")))]
    pub fn stop(&self) {
        match self.0 {}
    }
}

impl Drop for AccessoryWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(any(test, target_os = "ios"))]
pub(crate) fn picker_result(error: Option<(bool, isize)>) -> Result<()> {
    let code = match error {
        None | Some((true, 0)) => return Ok(()), // Already connected; refresh snapshot.
        Some((true, 1)) => ErrorCode::NotFound,
        Some((true, 2)) => ErrorCode::Cancelled,
        Some(_) => ErrorCode::Io,
    };
    Err(
        Error::new(code, "ExternalAccessory picker did not complete")
            .with_os_error(error.map_or(0, |(_, code)| code as i32)),
    )
}

#[cfg(test)]
#[path = "../tests/unit/accessory.rs"]
mod tests;
