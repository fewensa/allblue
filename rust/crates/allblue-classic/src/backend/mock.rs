#![forbid(unsafe_code)]

use crate::{
    discovery::ScanSink, ClassicBackend, ClassicConnection, ClassicDevice, ClassicEndpoint,
};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, PoisonError, Weak},
};

#[derive(Default)]
struct Stream {
    state: Mutex<(VecDeque<u8>, bool)>,
    changed: Condvar,
}
impl ClassicConnection for Stream {
    fn read(&self, buffer: &mut [u8]) -> Result<usize> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self
            .changed
            .wait_while(state, |(q, closed)| q.is_empty() && !*closed)
            .unwrap_or_else(PoisonError::into_inner);
        let count = buffer.len().min(state.0.len());
        for (byte, value) in buffer.iter_mut().zip(state.0.drain(..count)) {
            *byte = value;
        }
        Ok(count)
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.1 {
            return Err(Error::disconnected());
        }
        state.0.extend(bytes);
        self.changed.notify_one();
        Ok(bytes.len())
    }
    fn close(&self) -> Result<()> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.changed.notify_all();
        Ok(())
    }
}

type Subscription = Mutex<Option<Arc<dyn ScanSink>>>;
struct Scan(Arc<Subscription>);
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

#[derive(Default)]
pub struct MockBackend {
    devices: Vec<ClassicDevice>,
    scans: Mutex<Vec<Weak<Subscription>>>,
    latest: Mutex<Weak<Stream>>,
}
impl MockBackend {
    pub fn new(devices: Vec<ClassicDevice>) -> Self {
        Self {
            devices,
            ..Self::default()
        }
    }
    pub fn advertise(&self, device: ClassicDevice) {
        let scans = self
            .scans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for scan in scans.into_iter().filter_map(|s| s.upgrade()) {
            let sink = scan.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if let Some(sink) = sink {
                sink.found(device.clone());
            }
        }
    }
    pub fn disconnect(&self) -> Result<()> {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .upgrade()
            .ok_or_else(Error::disconnected)?
            .close()
    }
}
impl ClassicBackend for MockBackend {
    fn devices(&self) -> Result<Vec<ClassicDevice>> {
        Ok(self.devices.clone())
    }
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let scan = Arc::new(Mutex::new(Some(sink)));
        let mut scans = self.scans.lock().unwrap_or_else(PoisonError::into_inner);
        scans.retain(|scan| scan.strong_count() > 0);
        scans.push(Arc::downgrade(&scan));
        Ok(Box::new(Scan(scan)))
    }
    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
        if !self.devices.is_empty() && !self.devices.iter().any(|d| d.id == endpoint.device_id) {
            return Err(Error::new(ErrorCode::NotFound, "Unknown Classic device"));
        }
        let stream = Arc::new(Stream::default());
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(&stream);
        Ok(stream)
    }
}
