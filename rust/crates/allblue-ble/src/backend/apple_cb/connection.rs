#![forbid(unsafe_code)]

use super::{adapter::Session, state::lock};
use crate::{
    BleConnection, Characteristic, DiscoveredService, NotificationHandler, Uuid, WritePropertyMode,
};
use allblue_core::{Error, ErrorCode, InboundSink, Result};
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Arc, Mutex},
};

pub(super) struct Connection {
    session: Session,
    handles: Mutex<HashMap<(Uuid, Uuid), usize>>,
    // CoreBluetooth replies have no request ID. Keep one synchronous request in flight.
    operation: Mutex<()>,
}
impl Connection {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            handles: Mutex::new(HashMap::new()),
            operation: Mutex::new(()),
        }
    }
    fn handle(&self, s: Uuid, c: Uuid) -> Result<usize> {
        lock(&self.handles)
            .get(&(s, c))
            .copied()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown GATT characteristic"))
    }
}
impl BleConnection for Connection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        let _request = lock(&self.operation);
        self.session.central.services()?;
        let native = self.session.state.wait(None, |p| p.services.take())?;
        let mut handles = HashMap::new();
        let mut services = Vec::new();
        for service in native {
            let uuid = service.uuid.parse()?;
            let mut characteristics = vec![];
            for (index, id, properties) in service.characteristics {
                let id = id.parse()?;
                handles.entry((uuid, id)).or_insert(index);
                characteristics.push(Characteristic {
                    uuid: id,
                    properties,
                });
            }
            services.push(DiscoveredService {
                uuid,
                characteristics,
            });
        }
        *lock(&self.handles) = handles;
        Ok(services)
    }
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let mut p = lock(&self.session.state.pending);
        if let Some(e) = &p.closed {
            return Err(e.clone());
        }
        p.sink = Some(sink);
        Ok(())
    }
    fn subscribe(&self, s: Uuid, c: Uuid, handler: NotificationHandler) -> Result<()> {
        let _request = lock(&self.operation);
        let id = self.handle(s, c)?;
        let state = &self.session.state;
        let old = {
            let mut p = lock(&state.pending);
            if p.reads.contains_key(&id) {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "Characteristic read is pending",
                ));
            }
            p.handlers.insert(id, handler)
        };
        let result = self
            .session
            .central
            .subscribe(id)
            .and_then(|()| state.wait(None, |p| p.subscription.take()));
        if result.is_err() {
            let mut p = lock(&state.pending);
            p.handlers.remove(&id);
            if let Some(old) = old {
                p.handlers.insert(id, old);
            }
        }
        result
    }
    fn read_characteristic(
        &self,
        s: Uuid,
        c: Uuid,
        timeout: std::time::Duration,
    ) -> Result<Vec<u8>> {
        let started = std::time::Instant::now();
        let id = self.handle(s, c)?;
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let mut p = lock(&self.session.state.pending);
            if let Some(e) = &p.closed {
                return Err(e.clone());
            }
            // CoreBluetooth uses the same callback for reads and notifications.
            if p.handlers.contains_key(&id) {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "Notifications active on read characteristic",
                ));
            }
            if p.reads.contains_key(&id) {
                return Err(Error::new(ErrorCode::Busy, "Read already pending"));
            }
            p.reads.insert(id, tx);
        }
        if let Err(e) = self.session.central.read(id) {
            lock(&self.session.state.pending).reads.remove(&id);
            return Err(e);
        }
        // Keep a timed-out slot until the native callback drains its outstanding request.
        rx.recv_timeout(timeout.saturating_sub(started.elapsed()))
            .map_err(|_| Error::timeout())?
    }

    fn read_rssi(&self) -> Result<i16> {
        let _request = lock(&self.operation);
        self.session.central.rssi()?;
        self.session.state.wait(None, |p| p.rssi.take())
    }
    fn negotiated_mtu(&self) -> usize {
        self.session.central.mtu().unwrap_or(23)
    }
    fn is_write_ready(&self) -> bool {
        self.session.state.ready.load(Ordering::Acquire)
    }
    fn write(&self, s: Uuid, c: Uuid, property: WritePropertyMode, data: &[u8]) -> Result<usize> {
        let _request = lock(&self.operation);
        let id = self.handle(s, c)?;
        let response = property == WritePropertyMode::WithResponse;
        while !self.session.central.write(id, response, data)? {
            self.session
                .state
                .wait(None, |_| self.is_write_ready().then_some(Ok(())))?;
        }
        if response {
            self.session.state.wait(None, |p| p.write.take())?;
        }
        Ok(data.len())
    }
    fn close(&self) -> Result<()> {
        self.session.close();
        Ok(())
    }
}
