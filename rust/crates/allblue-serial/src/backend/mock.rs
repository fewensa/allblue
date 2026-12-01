#![forbid(unsafe_code)]
use crate::discovery::device;
use crate::driver::{start_reader, Duplex};
use crate::{InputLine, OutputLine, SerialBackend, SerialConnection, SerialEndpoint};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
    SerialDetail,
};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};

#[derive(Default)]
struct Inventory {
    ports: BTreeMap<String, SerialDetail>,
    scans: Vec<Weak<Scan>>,
    connections: Vec<(String, Weak<Loopback>)>,
}
#[derive(Default)]
pub struct MockSerialBackend {
    inventory: Mutex<Inventory>,
}
impl MockSerialBackend {
    pub fn inject_error(&self, path: &str, error: Error) {
        let mut inv = self
            .inventory
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        inv.connections.retain(|(id, weak)| {
            let Some(port) = weak.upgrade() else {
                return false;
            };
            if id == path {
                port.state
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .failure = Some(error.clone());
                port.ready.notify_all();
            }
            true
        });
    }
    /// Add a loopback port and announce it to active scans.
    pub fn add_port(&self, port: SerialDetail) {
        let scans = {
            let mut inv = self
                .inventory
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if inv.ports.insert(port.path.clone(), port.clone()).as_ref() == Some(&port) {
                return;
            }
            inv.scans.retain(|s| s.strong_count() > 0);
            inv.scans
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for scan in scans {
            scan.push(port.clone());
        }
    }
}
struct Scan {
    sink: Mutex<Option<Arc<dyn DiscoverySink>>>,
}
impl Scan {
    fn push(&self, port: SerialDetail) {
        let sink = self
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(s) = sink {
            s.push_device(device(port));
        }
    }
}
struct Subscription(Arc<Scan>);
impl DiscoveryBackend for Subscription {
    fn stop(&self) {
        self.0
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}
impl SerialBackend for MockSerialBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        Ok(self
            .inventory
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ports
            .values()
            .cloned()
            .map(device)
            .collect())
    }
    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        let scan = Arc::new(Scan {
            sink: Mutex::new(Some(sink)),
        });
        let initial = {
            let mut inv = self
                .inventory
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            inv.scans.retain(|s| s.strong_count() > 0);
            inv.scans.push(Arc::downgrade(&scan));
            inv.ports.values().cloned().collect::<Vec<_>>()
        };
        for p in initial {
            scan.push(p);
        }
        Ok(Box::new(Subscription(scan)))
    }
    fn open_port(
        &self,
        endpoint: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialConnection>> {
        let mut inv = self
            .inventory
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !inv.ports.contains_key(&endpoint.path) {
            return Err(Error::new(ErrorCode::NotFound, "Unknown mock serial port"));
        }
        let port = Arc::new(Loopback::default());
        inv.connections.retain(|(_, c)| c.strong_count() > 0);
        inv.connections
            .push((endpoint.path.clone(), Arc::downgrade(&port)));
        drop(inv);
        start_reader(port, sink)
    }
}

#[derive(Default)]
struct State {
    input: VecDeque<u8>,
    closed: bool,
    failure: Option<Error>,
    dtr: bool,
    rts: bool,
}
#[derive(Default)]
struct Loopback {
    state: Mutex<State>,
    ready: Condvar,
}
impl Duplex for Loopback {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self
            .ready
            .wait_while(state, |s| {
                s.input.is_empty() && !s.closed && s.failure.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            return Err(Error::disconnected());
        }
        if let Some(error) = state.failure.take() {
            return Err(error);
        }
        let n = bytes.len().min(state.input.len());
        for (out, byte) in bytes.iter_mut().zip(state.input.drain(..n)) {
            *out = byte;
        }
        Ok(n)
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            return Err(Error::disconnected());
        }
        state.input.extend(bytes);
        self.ready.notify_one();
        Ok(bytes.len())
    }
    fn cancel(&self) -> Result<()> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.ready.notify_all();
        Ok(())
    }
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match line {
            OutputLine::Dtr => state.dtr = enabled,
            OutputLine::Rts => state.rts = enabled,
        }
        Ok(())
    }
    fn line(&self, line: InputLine) -> Result<bool> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(match line {
            InputLine::Dsr | InputLine::Dcd => state.dtr,
            InputLine::Cts => state.rts,
            InputLine::Ri => false,
        })
    }
    fn flush(&self) -> Result<()> {
        Ok(())
    }
    fn send_break(&self) -> Result<()> {
        Ok(())
    }
}
