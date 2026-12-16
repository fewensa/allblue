use super::{bus, connection::GattConnection, discovery, objects};
use crate::{Advertisement, BleBackend, BleConnection, ScanSink};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Linux BLE central. Each scan or link owns a separate BlueZ client session.
#[derive(Clone, Debug, Default)]
pub struct LinuxBluezBackend {
    pub(super) address: Option<String>,
}

pub fn default_backend() -> LinuxBluezBackend {
    LinuxBluezBackend::default()
}

impl LinuxBluezBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_bus_address(address: impl Into<String>) -> Self {
        Self {
            address: Some(address.into()),
        }
    }

    pub(super) fn bus(&self, timeout: Duration) -> Result<bus::Connection> {
        bus::open(self.address.as_deref(), timeout)
    }

    fn snapshot(result: Result<bus::Objects>) -> crate::BleAdapterState {
        use crate::BleAdapterState::*;
        let objects = match result {
            Ok(objects) => objects,
            Err(e) => {
                return match e.code() {
                    ErrorCode::Permission => Unauthorized,
                    ErrorCode::Unsupported => Unsupported,
                    _ => Unknown,
                };
            }
        };
        let mut result = Unsupported;
        for props in objects
            .values()
            .filter_map(|interfaces| interfaces.get(bus::ADAPTER))
        {
            match props
                .get("Powered")
                .and_then(allblue_pal::bluez::Property::flag)
            {
                Some(true) => return On,
                Some(false) if result != Unknown => result = Off,
                None => result = Unknown,
                _ => {}
            }
        }
        result
    }

    fn subscribe(&self) -> (Option<bus::Connection>, crate::BleAdapterState) {
        match self
            .bus(Duration::from_secs(2))
            .and_then(bus::watch_adapters)
        {
            Ok(bus) => {
                let initial = LinuxBluezBackend::snapshot(bus::objects(&bus));
                (Some(bus), initial)
            }
            Err(error) => (None, LinuxBluezBackend::snapshot(Err(error))),
        }
    }

    /// Observe adapter power and topology signals on this configured bus.
    pub fn watch_adapter_state(&self) -> Result<crate::BleObserver<crate::BleAdapterState>> {
        let backend = self.clone();
        let (mut connection, initial) = backend.subscribe();
        crate::BleObserver::from_changes(initial, move |cancelled| {
            while !cancelled(Duration::ZERO) {
                if let Some(bus) = &connection {
                    match bus.adapter_changed() {
                        Ok(false) => continue,
                        Ok(true) => return Ok(LinuxBluezBackend::snapshot(bus::objects(bus))),
                        Err(_) => {
                            connection = None;
                            return Ok(crate::BleAdapterState::Unknown);
                        }
                    }
                }
                if cancelled(Duration::from_secs(1)) {
                    break;
                }
                let (bus, state) = backend.subscribe();
                connection = bus;
                return Ok(state);
            }
            Err(Error::cancelled("BlueZ watch cancelled"))
        })
    }
}

impl BleBackend for LinuxBluezBackend {
    fn adapter_state(&self) -> Result<crate::BleAdapterState> {
        Ok(Self::snapshot(
            self.bus(Duration::from_secs(2))
                .and_then(|b| bus::objects(&b)),
        ))
    }
    fn devices(&self) -> Result<Vec<Advertisement>> {
        let objects = bus::objects(&self.bus(Duration::from_secs(10))?)?;
        let adapter = objects::adapter(&objects)?;
        Ok(objects
            .iter()
            .filter(|(p, _)| objects::child(p, &adapter))
            .filter_map(|(p, i)| Some(objects::advertisement(p, i.get(bus::DEVICE)?)))
            .collect())
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        discovery::start(self, sink)
    }

    fn connect(&self, device_id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        // Bus authentication and synchronous method calls can both outlive the deadline.
        // The worker retains ownership of a partial link and cleans it up on late return.
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Connect timeout out of range"))?;
        let backend = self.clone();
        let id = device_id.to_owned();
        let (send, receive) = mpsc::sync_channel(1);
        let reply = Arc::new(Mutex::new(None));
        let pending = reply.clone();
        allblue_core::spawn_worker(
            Some("bluez-connect"),
            Box::new(move || {
                // Publish before waking the caller. A caller that times out
                // leaves the worker to drop any late connection.
                let result = GattConnection::open(&backend, &id, deadline);
                *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                let _ = send.send(());
            }),
        )
        .map_err(bus::io)?;
        receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .and_then(|()| {
                reply
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .ok_or(mpsc::RecvTimeoutError::Disconnected)
            })
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => {
                    Error::new(ErrorCode::Timeout, "Bluetooth connection timed out")
                }
                mpsc::RecvTimeoutError::Disconnected => {
                    Error::new(ErrorCode::Internal, "Bluetooth connection worker stopped")
                }
            })?
            .map(|link| Arc::new(link) as Arc<dyn BleConnection>)
    }
}
