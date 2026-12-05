use allblue_core::{ALLBlueDevice, Error, ErrorCode, Result};
#[cfg(any(target_os = "android", test))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum UsbHotplugKind {
    Attached = 1,
    PermissionGranted = 2,
    Detached = 3,
}

#[derive(Clone, Debug)]
pub struct UsbHotplugEvent {
    pub kind: UsbHotplugKind,
    pub device: ALLBlueDevice,
}

#[cfg(any(target_os = "android", test))]
struct Events {
    sender: mpsc::SyncSender<Result<UsbHotplugEvent>>,
    overflow: AtomicBool,
}
#[cfg(any(target_os = "android", test))]
pub struct UsbHotplugWatcher {
    events: Arc<Events>,
    receiver: Mutex<mpsc::Receiver<Result<UsbHotplugEvent>>>,
}

// Only Android can create a watcher. On other platforms its API type remains
// available, without instantiating the unreachable receive queue.
#[cfg(not(any(target_os = "android", test)))]
pub struct UsbHotplugWatcher(std::convert::Infallible);

impl UsbHotplugWatcher {
    /// Wait up to the supplied timeout. Zero checks the queue immediately.
    pub fn next_timeout(&self, timeout: Duration) -> Result<Option<UsbHotplugEvent>> {
        #[cfg(not(any(target_os = "android", test)))]
        {
            let _ = timeout;
            match self.0 {}
        }
        #[cfg(any(target_os = "android", test))]
        {
            let rx = self.receiver.lock().unwrap_or_else(|e| e.into_inner());
            if self.events.overflow.load(Ordering::Acquire) {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "USB hotplug queue overflowed; resubscribe and refresh devices",
                ));
            }
            match rx.recv_timeout(timeout) {
                Ok(event) => event.map(Some),
                Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
                Err(mpsc::RecvTimeoutError::Disconnected) => Err(Error::disconnected()),
            }
        }
    }
}

#[cfg(any(target_os = "android", test))]
mod bus {
    use super::*;
    use std::sync::Weak;
    static LISTENERS: Mutex<Vec<Weak<Events>>> = Mutex::new(Vec::new());
    pub(super) fn subscribe() -> UsbHotplugWatcher {
        let (sender, receiver) = mpsc::sync_channel(256);
        let events = Arc::new(Events {
            sender,
            overflow: AtomicBool::new(false),
        });
        let mut listeners = LISTENERS.lock().unwrap_or_else(|e| e.into_inner());
        listeners.retain(|w| w.strong_count() > 0);
        listeners.push(Arc::downgrade(&events));
        UsbHotplugWatcher {
            events,
            receiver: Mutex::new(receiver),
        }
    }
    pub(crate) fn publish(event: Result<UsbHotplugEvent>) {
        LISTENERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|weak| {
                let Some(events) = weak.upgrade() else {
                    return false;
                };
                match events.sender.try_send(event.clone()) {
                    Ok(()) => true,
                    Err(mpsc::TrySendError::Full(_)) => {
                        events.overflow.store(true, Ordering::Release);
                        false
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => false,
                }
            });
    }
}
#[cfg(target_os = "android")]
pub(crate) use bus::publish;

/// Subscribe to future Android USB attachment, grant and detach observations.
pub fn watch_hotplug() -> Result<UsbHotplugWatcher> {
    #[cfg(target_os = "android")]
    {
        use crate::UsbTransportBackend;
        let watcher = bus::subscribe();
        crate::backend::android_host::AndroidUsbBackend.devices()?;
        Ok(watcher)
    }
    #[cfg(not(target_os = "android"))]
    Err(Error::new(
        ErrorCode::Unsupported,
        "Android UsbManager hotplug requires an Android host",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_subscriber_receives_attachment_grant_and_detach_in_order() -> Result<()> {
        let a = bus::subscribe();
        let b = bus::subscribe();
        let kinds = [
            UsbHotplugKind::Attached,
            UsbHotplugKind::PermissionGranted,
            UsbHotplugKind::Detached,
        ];
        for kind in kinds {
            bus::publish(Ok(UsbHotplugEvent {
                kind,
                device: crate::discovery::device(
                    "id".into(),
                    None,
                    crate::UsbDetail {
                        vid: 1,
                        pid: 2,
                        ..Default::default()
                    },
                ),
            }));
        }
        for watcher in [a, b] {
            for kind in kinds {
                let event = watcher
                    .next_timeout(Duration::ZERO)?
                    .ok_or_else(Error::timeout)?;
                assert_eq!(event.kind, kind);
                assert_eq!(event.device.id, "id");
            }
            assert!(watcher.next_timeout(Duration::ZERO)?.is_none());
        }
        Ok(())
    }
}
