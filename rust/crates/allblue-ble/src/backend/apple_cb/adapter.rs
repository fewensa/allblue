#![forbid(unsafe_code)]

use super::native::Central;
use super::{
    connection::Connection,
    state::{advertisement, disconnected, lock, State},
};
use crate::{Advertisement, BleBackend, BleConnection, ScanSink};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct AppleCbBackend;

pub fn default_backend() -> AppleCbBackend {
    AppleCbBackend
}

pub(super) struct Session {
    pub central: Central,
    pub state: Arc<State>,
}
impl Session {
    fn new(scan: Option<Arc<dyn ScanSink>>, until: Option<Instant>) -> Result<Self> {
        let state = State::new(scan)?;
        let events = state.clone();
        let central = Central::new(Arc::new(move |event| events.event(event)));
        let session = Self { state, central };
        session.state.wait(until, |p| p.powered.then_some(Ok(())))?;
        Ok(session)
    }
    pub fn close(&self) {
        lock(&self.state.pending).scan.take();
        self.state.close(
            disconnected(),
            allblue_core::DisconnectReason::new(allblue_core::DisconnectKind::LocalClose),
        );
        self.central.close();
    }
}
impl DiscoveryBackend for Session {
    fn stop(&self) {
        self.close();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

impl BleBackend for AppleCbBackend {
    fn adapter_state(&self) -> Result<crate::BleAdapterState> {
        Ok(super::native::passive_state())
    }
    fn devices(&self) -> Result<Vec<Advertisement>> {
        let session = Session::new(None, None)?;
        Ok(session
            .central
            .devices()?
            .into_iter()
            .map(advertisement)
            .collect())
    }
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let session = Session::new(Some(sink), None)?;
        session.central.scan()?;
        Ok(Box::new(session))
    }
    fn connect(&self, id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        let until = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Connect timeout out of range"))?;
        let session = Session::new(None, Some(until))?;
        session.central.connect(id)?;
        session.state.wait(Some(until), |p| p.connected.take())?;
        Ok(Arc::new(Connection::new(session)))
    }
}
