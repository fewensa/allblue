#![forbid(unsafe_code)]

use super::{adapter::Session, state::lock};
use crate::{
    BleConnection, BleReadControl, BleReadMatcher, BleReadOperation, BleReadPolicy, Characteristic,
    DiscoveredService, NotificationHandler, Uuid, WriteControl, WritePropertyMode,
};
use allblue_core::{Error, ErrorCode, InboundSink, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

pub(super) struct Connection {
    session: Session,
    handles: Mutex<HashMap<(Uuid, Uuid), usize>>,
    mtu: AtomicUsize,
    // These synchronous control-plane requests use shared result slots.
    operation: Mutex<()>,
}
impl Connection {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            handles: Mutex::new(HashMap::new()),
            mtu: AtomicUsize::new(23),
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
    fn corebluetooth_handles(&self) -> Result<(*mut std::ffi::c_void, *mut std::ffi::c_void)> {
        self.session.central.handles()
    }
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
        self.negotiated_mtu();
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
        let mut old = None;
        let result = self
            .session
            .central
            .subscribe(id, || {
                old = Some(lock(&state.pending).handlers.insert(id, handler))
            })
            .and_then(|()| state.wait(None, |p| p.subscription.take()));
        if let (Err(_), Some(old)) = (&result, old) {
            let mut p = lock(&state.pending);
            p.handlers.remove(&id);
            if let Some(old) = old.filter(|_| p.closed.is_none()) {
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
        self.session
            .central
            .read(self.handle(s, c)?, None)?
            .wait(timeout.saturating_sub(started.elapsed()))?
            .ok_or_else(Error::timeout)
    }

    fn begin_read(&self, s: Uuid, c: Uuid, policy: BleReadPolicy) -> Result<BleReadOperation> {
        self.session.central.read(self.handle(s, c)?, Some(policy))
    }

    fn begin_read_with_control(
        &self,
        s: Uuid,
        c: Uuid,
        matcher: Option<BleReadMatcher>,
        control: &BleReadControl,
    ) -> Result<BleReadOperation> {
        self.session
            .central
            .read_with_control(self.handle(s, c)?, matcher, control)
    }

    fn read_rssi(&self) -> Result<i16> {
        let _request = lock(&self.operation);
        self.session.central.rssi()?;
        self.session.state.wait(None, |p| p.rssi.take())
    }
    fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        (
            None,
            self.session
                .central
                .mtu()
                .ok()
                .and_then(|n| n.checked_sub(3)),
        )
    }
    fn supports_mtu_updates(&self) -> bool {
        false
    }
    fn negotiated_mtu(&self) -> usize {
        let mtu = self.session.central.mtu().unwrap_or(23);
        self.mtu.store(mtu, Ordering::Release);
        mtu
    }
    fn is_write_ready(&self) -> bool {
        self.session.state.ready.load(Ordering::Acquire)
    }
    fn write_capabilities(&self, property: WritePropertyMode) -> allblue_core::WriteCapabilities {
        crate::write_interrupt::capabilities(property)
    }
    fn write_tracked(
        &self,
        s: Uuid,
        c: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        cancellation: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.session.central.write_tracked(
            self.handle(s, c)?,
            property == WritePropertyMode::WithResponse,
            packet,
            cancellation,
            submitted,
        )
    }
    fn controlled_write_mtu(&self) -> Option<usize> {
        Some(self.mtu.load(Ordering::Acquire))
    }
    fn write_with_control(
        &self,
        s: Uuid,
        c: Uuid,
        property: WritePropertyMode,
        data: &[u8],
        control: &WriteControl,
    ) -> Result<usize> {
        self.session.central.write(
            self.handle(s, c)?,
            property == WritePropertyMode::WithResponse,
            data,
            Some(control),
        )
    }
    fn write(&self, s: Uuid, c: Uuid, property: WritePropertyMode, data: &[u8]) -> Result<usize> {
        let _request = lock(&self.operation);
        self.session.central.write(
            self.handle(s, c)?,
            property == WritePropertyMode::WithResponse,
            data,
            None,
        )
    }
    fn close(&self) -> Result<()> {
        self.session.close();
        Ok(())
    }
}
