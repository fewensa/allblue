#![forbid(unsafe_code)]

//! In-memory adapter. Tests advance the transmit queue and radio events explicitly.
use crate::{
    Advertisement, BleBackend, BleConnection, DiscoveredService, NotificationHandler, ScanSink,
    Uuid, WritePropertyMode,
};
use allblue_core::{ConnectionState, DiscoveryBackend, Error, ErrorCode, InboundSink, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
pub struct MockPeripheral {
    pub device: Advertisement,
    pub services: Vec<DiscoveredService>,
    pub att_mtu: usize,
    /// Optional finite OS queue. Each accepted write consumes one slot.
    pub write_slots: Option<usize>,
    /// Notifications delivered synchronously during CCCD enablement.
    pub on_subscribe: BTreeMap<Uuid, Vec<Vec<u8>>>,
    pub reject_subscription: Option<Uuid>,
}

impl MockPeripheral {
    pub fn new(device: Advertisement, services: Vec<DiscoveredService>) -> Self {
        Self {
            device,
            services,
            att_mtu: 23,
            write_slots: None,
            on_subscribe: BTreeMap::new(),
            reject_subscription: None,
        }
    }
}

#[derive(Default)]
struct Scanner {
    next_id: u64,
    sinks: BTreeMap<u64, Arc<dyn ScanSink>>,
}

struct Scan {
    scanner: Arc<Mutex<Scanner>>,
    id: u64,
}

impl DiscoveryBackend for Scan {
    fn stop(&self) {
        lock(&self.scanner).sinks.remove(&self.id);
    }
}

pub struct MockBleBackend {
    peripheral: MockPeripheral,
    scanner: Arc<Mutex<Scanner>>,
    last: Mutex<Option<Arc<MockConnection>>>,
}

impl MockBleBackend {
    pub fn new(peripheral: MockPeripheral) -> Self {
        Self {
            peripheral,
            scanner: Arc::default(),
            last: Mutex::default(),
        }
    }

    pub fn last_connection(&self) -> Option<Arc<MockConnection>> {
        lock(&self.last).clone()
    }

    pub fn active_scans(&self) -> usize {
        lock(&self.scanner).sinks.len()
    }

    pub fn advertise(&self, device: Advertisement) {
        let sinks: Vec<_> = lock(&self.scanner).sinks.values().cloned().collect();
        for sink in sinks {
            sink.advertisement(device.clone());
        }
    }
}

impl BleBackend for MockBleBackend {
    fn devices(&self) -> Result<Vec<Advertisement>> {
        Ok(vec![self.peripheral.device.clone()])
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let mut scanner = lock(&self.scanner);
        let id = scanner.next_id;
        scanner.next_id += 1;
        scanner.sinks.insert(id, sink);
        Ok(Box::new(Scan {
            scanner: self.scanner.clone(),
            id,
        }))
    }

    fn connect(&self, device_id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        self.connect_with_mtu(device_id, timeout, None)
    }

    fn connect_with_mtu(
        &self,
        device_id: &str,
        _: Duration,
        preferred: Option<u16>,
    ) -> Result<Arc<dyn BleConnection>> {
        if self.peripheral.device.id != device_id {
            return Err(Error::new(ErrorCode::NotFound, "Unknown peripheral"));
        }
        let connection = Arc::new(MockConnection {
            peripheral: self.peripheral.clone(),
            state: Mutex::new(Link {
                att_mtu: preferred.map_or(self.peripheral.att_mtu, |n| {
                    usize::from(n.clamp(23, 517)).min(self.peripheral.att_mtu)
                }),
                slots: self.peripheral.write_slots,
                ..Link::default()
            }),
            changed: Condvar::new(),
        });
        *lock(&self.last) = Some(connection.clone());
        Ok(connection)
    }
}

#[derive(Default)]
struct Link {
    closed: bool,
    att_mtu: usize,
    slots: Option<usize>,
    sink: Option<Arc<dyn InboundSink>>,
    handlers: BTreeMap<(Uuid, Uuid), NotificationHandler>,
    subscriptions: Vec<Uuid>,
    writes: Vec<Vec<u8>>,
    values: BTreeMap<(Uuid, Uuid), Vec<u8>>,
    readiness_checks: usize,
}

pub struct MockConnection {
    peripheral: MockPeripheral,
    state: Mutex<Link>,
    changed: Condvar,
}

impl MockConnection {
    fn open_state(&self) -> Result<MutexGuard<'_, Link>> {
        let state = lock(&self.state);
        if state.closed {
            Err(Error::disconnected())
        } else {
            Ok(state)
        }
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }
    pub fn writes(&self) -> Vec<Vec<u8>> {
        lock(&self.state).writes.clone()
    }
    pub fn subscriptions(&self) -> Vec<Uuid> {
        lock(&self.state).subscriptions.clone()
    }

    pub fn set_read_value(&self, service: Uuid, characteristic: Uuid, value: Vec<u8>) {
        lock(&self.state)
            .values
            .insert((service, characteristic), value);
        self.changed.notify_all();
    }

    pub fn set_att_mtu(&self, mtu: usize) {
        lock(&self.state).att_mtu = mtu;
    }

    /// Replace the number of free OS queue slots and signal a ready transition.
    pub fn set_write_slots(&self, slots: Option<usize>) {
        let sink = {
            let mut state = lock(&self.state);
            state.slots = slots;
            state.sink.clone()
        };
        if slots != Some(0) {
            if let Some(sink) = sink {
                sink.notify_write_ready();
            }
        }
    }

    /// Synchronize with a writer sampling OS readiness, without polling or sleeps.
    pub fn wait_for_readiness_checks(&self, count: usize, timeout: Duration) -> bool {
        let (state, _) = self
            .changed
            .wait_timeout_while(lock(&self.state), timeout, |s| {
                s.readiness_checks < count && !s.closed
            })
            .unwrap_or_else(PoisonError::into_inner);
        state.readiness_checks >= count
    }

    pub fn notify(&self, service: Uuid, characteristic: Uuid, bytes: &[u8]) -> Result<()> {
        let handler = self
            .open_state()?
            .handlers
            .get(&(service, characteristic))
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "CCCD is disabled"))?;
        handler(bytes);
        Ok(())
    }

    pub fn disconnect(&self) {
        let sink = {
            let mut state = lock(&self.state);
            state.closed = true;
            state.handlers.clear();
            state.sink.take()
        };
        self.changed.notify_all();
        if let Some(sink) = sink {
            sink.notify_state_changed(ConnectionState::Disconnected);
        }
    }
}

impl BleConnection for MockConnection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        drop(self.open_state()?);
        Ok(self.peripheral.services.clone())
    }

    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        self.open_state()?.sink = Some(sink);
        Ok(())
    }

    fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        handler: NotificationHandler,
    ) -> Result<()> {
        if self.peripheral.reject_subscription == Some(characteristic) {
            return Err(Error::new(ErrorCode::Io, "CCCD enable failed"));
        }
        {
            let mut state = self.open_state()?;
            state.subscriptions.push(characteristic);
            state
                .handlers
                .insert((service, characteristic), handler.clone());
        }
        if let Some(frames) = self.peripheral.on_subscribe.get(&characteristic) {
            for frame in frames {
                handler(frame);
            }
        }
        Ok(())
    }

    fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        (Some(self.negotiated_mtu()), None)
    }
    fn supports_mtu_updates(&self) -> bool {
        true
    }
    fn negotiated_mtu(&self) -> usize {
        lock(&self.state).att_mtu
    }
    fn read_characteristic(&self, s: Uuid, c: Uuid, timeout: Duration) -> Result<Vec<u8>> {
        let chr = self
            .peripheral
            .services
            .iter()
            .find(|entry| entry.uuid == s)
            .and_then(|service| service.characteristics.iter().find(|entry| entry.uuid == c))
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown GATT characteristic"))?;
        if !chr.can_read() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Characteristic is not readable",
            ));
        }
        let (state, _) = self
            .changed
            .wait_timeout_while(self.open_state()?, timeout, |state| {
                !state.closed && !state.values.contains_key(&(s, c))
            })
            .unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            return Err(Error::disconnected());
        }
        state
            .values
            .get(&(s, c))
            .cloned()
            .ok_or_else(Error::timeout)
    }

    fn read_rssi(&self) -> Result<i16> {
        drop(self.open_state()?);
        Ok(self.peripheral.device.detail.rssi)
    }

    fn is_write_ready(&self) -> bool {
        let mut state = lock(&self.state);
        state.readiness_checks += 1;
        self.changed.notify_all();
        !state.closed && state.slots != Some(0)
    }

    fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
    ) -> Result<usize> {
        let bit = match property {
            WritePropertyMode::WithResponse => crate::Characteristic::WRITE,
            WritePropertyMode::WithoutResponse => crate::Characteristic::WRITE_WITHOUT_RESPONSE,
            WritePropertyMode::Auto => 0,
        };
        if !self.peripheral.services.iter().any(|s| {
            s.uuid == service
                && s.characteristics
                    .iter()
                    .any(|c| c.uuid == characteristic && c.properties & bit != 0)
        }) {
            return Err(Error::new(
                ErrorCode::NotFound,
                "Characteristic does not support this write",
            ));
        }
        let mut state = self.open_state()?;
        if packet.len() > state.att_mtu.saturating_sub(3).clamp(20, 512) {
            return Err(Error::new(
                ErrorCode::PacketTooBig,
                "Packet exceeds ATT payload limit",
            ));
        }
        if let Some(slots) = &mut state.slots {
            *slots = slots
                .checked_sub(1)
                .ok_or_else(|| Error::new(ErrorCode::Busy, "Transmit queue is full"))?;
        }
        state.writes.push(packet.to_vec());
        Ok(packet.len())
    }

    fn close(&self) -> Result<()> {
        self.disconnect();
        Ok(())
    }
}
