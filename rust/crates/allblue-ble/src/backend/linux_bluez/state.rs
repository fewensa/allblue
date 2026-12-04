use super::bus::{self, Props, DEVICE, MANAGER, PROPERTIES};
use allblue_core::{DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink, Result};
use allblue_pal::unix::WakePipe;
use dbus::{Message, Path};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Status {
    dead: bool,
    revision: usize,
    sink: Option<Arc<dyn InboundSink>>,
}

pub(super) struct Link {
    pub notifications: Mutex<Vec<(String, crate::NotificationHandler)>>,
    pub wake: WakePipe,
    pub mtu: AtomicUsize,
    status: Mutex<Status>,
    changed: Condvar,
}

impl Link {
    pub fn new() -> Result<Self> {
        Ok(Self {
            notifications: Mutex::default(),
            wake: WakePipe::new().map_err(bus::io)?,
            mtu: AtomicUsize::new(0),
            status: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    pub fn revision(&self) -> Result<usize> {
        let state = lock(&self.status);
        if state.dead {
            Err(Error::disconnected())
        } else {
            Ok(state.revision)
        }
    }

    pub fn wait(&self, revision: usize, deadline: Instant) -> Result<()> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let (state, _) = self
            .changed
            .wait_timeout_while(lock(&self.status), remaining, |s| {
                !s.dead && s.revision == revision
            })
            .unwrap_or_else(|e| e.into_inner());
        if state.dead {
            return Err(Error::disconnected());
        }
        if state.revision == revision {
            return Err(Error::new(
                ErrorCode::Timeout,
                "Bluetooth services did not resolve in time",
            ));
        }
        Ok(())
    }

    pub fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let mut state = lock(&self.status);
        if state.dead {
            return Err(Error::disconnected());
        }
        state.sink = Some(sink);
        Ok(())
    }

    pub fn ready(&self) {
        let sink = lock(&self.status).sink.clone();
        if let Some(sink) = sink {
            sink.notify_write_ready();
        }
    }

    pub fn end(&self, reason: Option<DisconnectReason>) {
        let sink = {
            let mut state = lock(&self.status);
            state.dead = true;
            self.changed.notify_all();
            state.sink.take()
        };
        let _ = self.wake.wake();
        if let (Some(sink), Some(reason)) = (sink, reason) {
            sink.disconnect(reason);
        }
    }

    pub fn update_mtu(&self, mtu: u16) {
        self.mtu.store(usize::from(mtu).max(23), Ordering::Release);
    }

    pub fn signal(&self, path: &str, message: Result<Message>) {
        let message = match message {
            Ok(message) => message,
            Err(error) => {
                self.end(Some(
                    DisconnectReason::new(DisconnectKind::TransportError).with_error(error),
                ));
                return;
            }
        };

        match (message.interface().as_deref(), message.member().as_deref()) {
            (Some(MANAGER), Some("InterfacesRemoved")) => {
                if let Ok((removed, names)) = message.read2::<Path<'_>, Vec<String>>() {
                    if &*removed == path && names.iter().any(|n| n == DEVICE) {
                        self.end(Some(DisconnectReason::new(DisconnectKind::DeviceRemoved)))
                    }
                }
            }
            (Some(PROPERTIES), Some("PropertiesChanged")) => {
                let Some(source) = message.path() else { return };
                let handler = if &*source != path {
                    let handler = lock(&self.notifications)
                        .iter()
                        .find(|(p, _)| p == &*source)
                        .map(|(_, f)| f.clone());
                    if handler.is_none() {
                        return;
                    }
                    handler
                } else {
                    None
                };
                let Ok((iface, props, invalid)) = message.read3::<String, Props, Vec<String>>()
                else {
                    return;
                };
                if iface == bus::CHARACTERISTIC {
                    if let (Some(handler), Some(allblue_pal::bluez::Property::Bytes(bytes))) =
                        (handler, props.get("Value"))
                    {
                        handler(bytes);
                    }
                    return;
                }
                if iface != DEVICE {
                    return;
                }
                if props
                    .get("Connected")
                    .and_then(allblue_pal::bluez::Property::flag)
                    == Some(false)
                {
                    self.end(Some(DisconnectReason::new(
                        DisconnectKind::BluetoothLinkLost,
                    )));
                } else if props.contains_key("ServicesResolved")
                    || invalid.iter().any(|n| n == "ServicesResolved")
                {
                    lock(&self.status).revision += 1;
                    self.changed.notify_all();
                }
            }
            _ => {}
        }
    }
}
