use super::{unix_termios::open_tty, AndroidUsbSerialBackend, SerialBackend, SerialConnection};
use crate::SerialEndpoint;
use allblue_core::{ALLBlueDevice, DiscoveryBackend, DiscoverySink, InboundSink, Result};
use std::sync::Arc;

/// Android may open a tty or PTY supplied by the host. Discovery stays on USB Host.
pub struct AndroidTtyBackend;

impl SerialBackend for AndroidTtyBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        AndroidUsbSerialBackend.list_ports()
    }

    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        AndroidUsbSerialBackend.watch_ports(sink)
    }

    fn open_port(
        &self,
        endpoint: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialConnection>> {
        open_tty(endpoint, sink)
    }
}
