#![forbid(unsafe_code)]

use super::{
    native,
    state::{
        canonical_android_address, scan_registry, session_registry, ClassicScanState,
        ClassicStreamState,
    },
};
use crate::{
    discovery::ScanSink, ClassicBackend, ClassicConnection, ClassicDevice, ClassicEndpoint,
};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub use super::native::register_java_vm;

#[derive(Default)]
pub struct AndroidClassic;

pub fn default_backend() -> AndroidClassic {
    AndroidClassic
}

struct AndroidClassicScan {
    handle: u64,
    state: Arc<ClassicScanState>,
    stopped: AtomicBool,
}

impl AndroidClassicScan {
    fn teardown(&self) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            scan_registry().remove(self.handle);
            self.state.stop();
            native::stop_discovery(self.handle);
        }
    }
}

impl DiscoveryBackend for AndroidClassicScan {
    fn stop(&self) {
        self.teardown();
    }
}

impl Drop for AndroidClassicScan {
    fn drop(&mut self) {
        self.teardown();
    }
}

struct AndroidClassicConnection {
    handle: u64,
    state: Arc<ClassicStreamState>,
    closed: AtomicBool,
}

impl Drop for AndroidClassicConnection {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

impl ClassicBackend for AndroidClassic {
    fn devices(&self) -> Result<Vec<ClassicDevice>> {
        native::get_bonded_devices()
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let state = ClassicScanState::new(sink)?;
        let handle = scan_registry().insert(&state);
        if let Err(err) = native::start_discovery(handle) {
            scan_registry().remove(handle);
            state.stop();
            return Err(err);
        }
        Ok(Box::new(AndroidClassicScan {
            handle,
            state,
            stopped: AtomicBool::new(false),
        }))
    }

    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
        if endpoint.connect_timeout.is_zero() {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Connection timeout must be positive",
            ));
        }
        if endpoint.direct_channel()?.is_some() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Android RFCOMM sockets select a service by UUID",
            ));
        }
        let address = canonical_android_address(&endpoint.device_id)?;
        let timeout_ms =
            i64::try_from(endpoint.connect_timeout.as_millis().max(1)).unwrap_or(i64::MAX);
        let state = ClassicStreamState::new();
        let handle = session_registry().insert(&state);
        let spp_uuid = endpoint.spp_uuid.to_string();
        if let Err(err) = native::connect(handle, &address, &spp_uuid, endpoint.secure, timeout_ms)
        {
            session_registry().remove(handle);
            state.close_local();
            return Err(err);
        }
        Ok(Arc::new(AndroidClassicConnection {
            handle,
            state,
            closed: AtomicBool::new(false),
        }))
    }
}

impl ClassicConnection for AndroidClassicConnection {
    fn read(&self, buffer: &mut [u8]) -> Result<usize> {
        self.state.read(buffer)
    }

    fn write(&self, bytes: &[u8]) -> Result<usize> {
        if self.closed.load(Ordering::Acquire) || self.state.is_closed() {
            return Err(Error::disconnected());
        }
        native::write(self.handle, bytes)
    }

    fn close(&self) -> Result<()> {
        if !self.closed.swap(true, Ordering::AcqRel) {
            session_registry().remove(self.handle);
            self.state.close_local();
            native::close_connection(self.handle);
        }
        Ok(())
    }
}
