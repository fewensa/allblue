use super::{bus, connection::GattConnection, discovery, objects};
use crate::{Advertisement, BleBackend, BleConnection, ScanSink};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::sync::{mpsc, Arc};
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

    pub(super) fn bus(&self, timeout: Duration) -> Result<zbus::blocking::Connection> {
        bus::open(self.address.as_deref(), timeout)
    }
}

impl BleBackend for LinuxBluezBackend {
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
        std::thread::Builder::new()
            .name("bluez-connect".into())
            .spawn(move || {
                let _ = send.send(GattConnection::open(&backend, &id, deadline));
            })
            .map_err(bus::io)?;
        receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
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
