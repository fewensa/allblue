use super::bus::{self, Props, DEVICE, MANAGER, PROPERTIES};
use allblue_core::{ConnectionState, Error, ErrorCode, InboundSink, Result};
use allblue_pal::unix::WakePipe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;
use zbus::{zvariant::OwnedObjectPath, Message};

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
    pub wake: WakePipe,
    pub mtu: AtomicUsize,
    status: Mutex<Status>,
    changed: Condvar,
}

impl Link {
    pub fn new() -> Result<Self> {
        Ok(Self {
            wake: WakePipe::new().map_err(bus::io)?,
            mtu: AtomicUsize::new(23),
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

    pub fn end(&self, notify: bool) {
        let sink = {
            let mut state = lock(&self.status);
            state.dead = true;
            self.changed.notify_all();
            state.sink.take()
        };
        let _ = self.wake.wake();
        if notify {
            if let Some(sink) = sink {
                sink.notify_state_changed(ConnectionState::Disconnected);
            }
        }
    }

    pub fn update_mtu(&self, mtu: u16) {
        self.mtu.store(usize::from(mtu).max(23), Ordering::Release);
    }

    pub fn signal(&self, path: &str, message: Result<Message>) {
        let Ok(message) = message else {
            self.end(true);
            return;
        };
        let header = message.header();
        let body = message.body();
        match (
            header.interface().map(|n| n.as_str()),
            header.member().map(|n| n.as_str()),
        ) {
            (Some(MANAGER), Some("InterfacesRemoved")) => {
                if let Ok((removed, names)) = body.deserialize::<(OwnedObjectPath, Vec<String>)>() {
                    if removed.as_str() == path && names.iter().any(|n| n == DEVICE) {
                        self.end(true)
                    }
                }
            }
            (Some(PROPERTIES), Some("PropertiesChanged"))
                if header.path().is_some_and(|p| p.as_str() == path) =>
            {
                let Ok((iface, props, invalid)) =
                    body.deserialize::<(String, Props, Vec<String>)>()
                else {
                    return;
                };
                if iface != DEVICE {
                    return;
                }
                if props.get("Connected").and_then(|v| bool::try_from(v).ok()) == Some(false) {
                    self.end(true);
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
