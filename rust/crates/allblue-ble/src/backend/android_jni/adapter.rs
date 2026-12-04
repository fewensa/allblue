#![forbid(unsafe_code)]

use super::{
    native,
    state::{disconnected, lock, scan_registry, session_registry, BleSessionState, ScanState},
};
use crate::{
    Advertisement, BleBackend, BleConnection, DiscoveredService, NotificationHandler, ScanSink,
    Uuid, WritePropertyMode,
};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, InboundSink, Result};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub use super::native::register_java_vm;

#[derive(Default)]
pub struct AndroidJniBackend;

pub fn default_backend() -> AndroidJniBackend {
    AndroidJniBackend
}

struct AndroidBleScan {
    handle: u64,
    state: Arc<ScanState>,
    stopped: AtomicBool,
}

impl AndroidBleScan {
    fn teardown(&self) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            scan_registry().remove(self.handle);
            self.state.stop();
            native::stop_scan(self.handle);
        }
    }
}

impl DiscoveryBackend for AndroidBleScan {
    fn stop(&self) {
        self.teardown();
    }
}

impl Drop for AndroidBleScan {
    fn drop(&mut self) {
        self.teardown();
    }
}

struct AndroidBleConnection {
    handle: u64,
    state: Arc<BleSessionState>,
    services: Vec<DiscoveredService>,
    operation: Mutex<()>,
    closed: AtomicBool,
}

impl Drop for AndroidBleConnection {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

impl BleBackend for AndroidJniBackend {
    fn adapter_state(&self) -> Result<crate::BleAdapterState> {
        native::adapter_state()
    }

    fn devices(&self) -> Result<Vec<Advertisement>> {
        native::get_connected_devices()
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let state = ScanState::new(sink)?;
        let handle = scan_registry().insert(&state);
        if let Err(err) = native::start_scan(handle) {
            scan_registry().remove(handle);
            state.stop();
            return Err(err);
        }
        Ok(Box::new(AndroidBleScan {
            handle,
            state,
            stopped: AtomicBool::new(false),
        }))
    }

    fn connect(&self, device_id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        self.connect_with_mtu(device_id, timeout, None)
    }

    fn connect_with_mtu(
        &self,
        device_id: &str,
        timeout: Duration,
        preferred: Option<u16>,
    ) -> Result<Arc<dyn BleConnection>> {
        if device_id.is_empty() || timeout.is_zero() {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Expected a device ID and positive connection timeout",
            ));
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Connect timeout out of range"))?;
        let normalized = super::state::normalize_android_address(device_id);
        let state = BleSessionState::new()?;
        let handle = session_registry().insert(&state);
        if let Err(err) =
            native::connect(handle, &normalized, preferred.unwrap_or(517).clamp(23, 517))
        {
            session_registry().remove(handle);
            state.fail(err.clone());
            return Err(err);
        }
        let services = match state.wait(Some(deadline), |p| p.connected.take()) {
            Ok(services) => services,
            Err(err) => {
                session_registry().remove(handle);
                state.fail(err.clone());
                native::close_connection(handle);
                return Err(err);
            }
        };
        Ok(Arc::new(AndroidBleConnection {
            handle,
            state,
            services,
            operation: Mutex::new(()),
            closed: AtomicBool::new(false),
        }))
    }
}

impl BleConnection for AndroidBleConnection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        Ok(self.services.clone())
    }

    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let mut p = lock(&self.state.pending);
        if let Some(err) = &p.closed {
            return Err(err.clone());
        }
        p.sink = Some(sink);
        Ok(())
    }

    fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        handler: NotificationHandler,
    ) -> Result<()> {
        let _guard = lock(&self.operation);
        let key = (service, characteristic);
        let previous = {
            let mut p = lock(&self.state.pending);
            if let Some(err) = &p.closed {
                return Err(err.clone());
            }
            p.subscription = None;
            p.handlers.insert(key, handler)
        };
        let result = native::enable_notifications(self.handle, service, characteristic)
            .and_then(|()| self.state.wait(None, |p| p.subscription.take()));
        if result.is_err() {
            let mut p = lock(&self.state.pending);
            p.handlers.remove(&key);
            if let Some(old) = previous {
                p.handlers.insert(key, old);
            }
        }
        result
    }

    fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        let mtu = self.state.observed_mtu.load(Ordering::Acquire);
        ((mtu > 0).then_some(mtu), None)
    }

    fn supports_mtu_updates(&self) -> bool {
        true
    }

    fn negotiated_mtu(&self) -> usize {
        self.state.mtu.load(Ordering::Acquire)
    }

    fn read_characteristic(&self, s: Uuid, c: Uuid, timeout: Duration) -> Result<Vec<u8>> {
        let start = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let mut pending = lock(&self.state.pending);
            if let Some(e) = &pending.closed {
                return Err(e.clone());
            }
            if pending.read.is_some() {
                return Err(Error::new(ErrorCode::Busy, "GATT read pending"));
            }
            pending.read = Some(tx);
        }
        if let Err(e) = native::read_characteristic(self.handle, s, c) {
            lock(&self.state.pending).read.take();
            return Err(e);
        }
        rx.recv_timeout(timeout.saturating_sub(start.elapsed()))
            .map_err(|_| Error::timeout())?
    }

    fn read_rssi(&self) -> Result<i16> {
        let _guard = lock(&self.operation);
        {
            let mut p = lock(&self.state.pending);
            if let Some(err) = &p.closed {
                return Err(err.clone());
            }
            p.rssi = None;
        }
        native::read_rssi(self.handle)?;
        self.state.wait(None, |p| p.rssi.take())
    }

    fn is_write_ready(&self) -> bool {
        self.state.ready.load(Ordering::Acquire)
    }

    fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
    ) -> Result<usize> {
        let _guard = lock(&self.operation);
        {
            let mut p = lock(&self.state.pending);
            if let Some(err) = &p.closed {
                return Err(err.clone());
            }
            p.write = None;
        }
        self.state.ready.store(false, Ordering::Release);
        let with_response = property == WritePropertyMode::WithResponse;
        native::write_characteristic(self.handle, service, characteristic, with_response, packet)?;
        self.state.wait(None, |p| p.write.take())?;
        Ok(packet.len())
    }

    fn write_capabilities(&self, property: WritePropertyMode) -> allblue_core::WriteCapabilities {
        allblue_core::WriteCapabilities {
            confirmation: if property == WritePropertyMode::WithResponse {
                allblue_core::WriteConfirmation::PeerAcknowledged
            } else {
                allblue_core::WriteConfirmation::OsAccepted
            },
            observes_submission: super::tracked_write::available(),
            datagram: false,
        }
    }

    fn write_tracked(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        cancellation: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancellation.check()?;
        if !super::tracked_write::available() {
            return self.write(service, characteristic, property, packet);
        }
        super::tracked_write::write(
            self.handle,
            service,
            characteristic,
            property,
            packet,
            || cancellation.check(),
            submitted,
        )
    }

    fn controlled_write_mtu(&self) -> Option<usize> {
        super::tracked_write::available().then(|| self.negotiated_mtu())
    }

    fn write_with_control(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        control: &allblue_core::WriteControl,
    ) -> Result<usize> {
        super::tracked_write::write(
            self.handle,
            service,
            characteristic,
            property,
            packet,
            || control.check(),
            &|| {},
        )
    }

    fn close(&self) -> Result<()> {
        if !self.closed.swap(true, Ordering::AcqRel) {
            session_registry().remove(self.handle);
            self.state.close(
                disconnected(),
                allblue_core::DisconnectReason::new(allblue_core::DisconnectKind::LocalClose),
            );
            native::close_connection(self.handle);
        }
        Ok(())
    }
}
