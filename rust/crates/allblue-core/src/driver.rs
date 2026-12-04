use crate::{ALLBlueDevice, ConnectionState, Error, Result, Transport};
use core::any::Any;

/// Driver callbacks. Channel implementations should hold a weak reference to
/// channel state so a driver can retain the sink for its entire lifetime.
pub trait InboundSink: Send + Sync + 'static {
    fn push_data(&self, bytes: &[u8]);
    fn push_packet(&self, bytes: &[u8], _source: crate::PacketSource) {
        self.push_data(bytes);
    }
    fn push_datagram(&self, bytes: &[u8], _remote: std::net::SocketAddr) {
        self.push_data(bytes);
    }
    fn push_flow_control(&self, bytes: &[u8]);
    fn push_flow_packet(&self, bytes: &[u8], _source: crate::PacketSource) {
        self.push_flow_control(bytes);
    }
    fn notify_write_ready(&self);
    fn notify_state_changed(&self, state: ConnectionState);
    /// Report a witnessed terminal event. Legacy sinks receive their normal
    /// terminal error or state notification.
    fn disconnect(&self, reason: crate::DisconnectReason) {
        if let Some(error) = reason.error {
            self.report_terminal_error(error);
        } else {
            self.notify_state_changed(ConnectionState::Disconnected);
        }
    }
    fn report_error(&self, err: Error);
    fn report_terminal_error(&self, err: Error) {
        self.report_error(err);
    }
}

pub trait RawDriver: Send + Sync + Any {
    fn transport(&self) -> Option<Transport>;
    fn max_packet_size(&self) -> usize;
    fn is_write_ready(&self) -> bool;
    fn write_packet(&self, packet: &[u8]) -> Result<usize>;
    fn ble_capability(&self) -> Option<&dyn crate::RawBleCapability> {
        None
    }
    fn write_capabilities(&self) -> crate::WriteCapabilities {
        crate::WriteCapabilities::default()
    }
    /// Call submitted only when the entire packet has crossed the driver
    /// submission boundary, before returning. Observe cancellation during any
    /// native wait that can be interrupted without affecting later writes.
    fn write_packet_tracked(
        &self,
        packet: &[u8],
        cancellation: &crate::WriteCancellation,
        _submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancellation.check()?;
        self.write_packet(packet)
    }
    fn close(&self) -> Result<()>;
    fn as_any(&self) -> &dyn Any;
}

/// Discovery callbacks may outlive the watcher that started the scan.
pub trait DiscoverySink: Send + Sync + 'static {
    fn complete(&self) {}
    fn push_device(&self, device: ALLBlueDevice);
    fn report_error(&self, err: Error);
}

pub trait DiscoveryBackend: Send + Sync + 'static {
    fn stop(&self);
}

/// Start a transport worker using a common thread entry point across backends.
pub fn spawn_worker(
    name: Option<&str>,
    run: Box<dyn FnOnce() + Send>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let mut builder = std::thread::Builder::new();
    if let Some(name) = name {
        builder = builder.name(name.to_owned());
    }
    builder.spawn(run)
}
