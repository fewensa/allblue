#![forbid(unsafe_code)]

use crate::{discovery::ScanSink, ClassicDevice, ClassicDiscoveryOptions, ClassicEndpoint};
use allblue_core::{
    Channel, ConnectionState, DiscoveryBackend, Error, ErrorCode, InboundSink, RawDriver, Result,
    Transport,
};
use std::{
    any::Any,
    sync::{Arc, Mutex, PoisonError},
};

pub trait ClassicBackend: Send + Sync {
    fn devices(&self) -> Result<Vec<ClassicDevice>>;
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>>;
    /// Start a scan with caller-selected discovery options. The default keeps
    /// the backend's existing scan behavior for downstream implementations.
    fn start_scan_with_options(
        &self,
        sink: Arc<dyn ScanSink>,
        _options: ClassicDiscoveryOptions,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        self.start_scan(sink)
    }
    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>>;
}

/// One full-duplex byte stream. Close must interrupt concurrent reads and writes,
/// including operations that start after the close signal.
pub trait ClassicConnection: Send + Sync {
    fn read(&self, buffer: &mut [u8]) -> Result<usize>;
    fn write(&self, bytes: &[u8]) -> Result<usize>;
    fn close(&self) -> Result<()>;
}

pub struct ClassicChannelDriver {
    connection: Mutex<Option<Arc<dyn ClassicConnection>>>,
}

impl ClassicChannelDriver {
    pub fn open(backend: &dyn ClassicBackend, mut endpoint: ClassicEndpoint) -> Result<Channel> {
        if endpoint.device_id.is_empty() || endpoint.connect_timeout.is_zero() {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Expected a device ID and positive connection timeout",
            ));
        }
        if endpoint.channel.overflow_policy == allblue_core::OverflowPolicy::TransportDefault {
            endpoint.channel.overflow_policy = allblue_core::OverflowPolicy::Block;
        }
        endpoint.direct_channel()?;
        endpoint.deadline()?;
        let connection = backend.connect(&endpoint)?;
        Channel::open_stream_with(endpoint.channel, |sink| {
            let reader = connection.clone();
            if let Err(e) = allblue_core::spawn_worker(
                Some("classic-reader"),
                Box::new(move || read_stream(reader, sink)),
            ) {
                let _ = connection.close();
                return Err(Error::new(ErrorCode::Io, e.to_string()));
            }
            Ok(Box::new(Self {
                connection: Mutex::new(Some(connection)),
            }))
        })
    }
}

fn read_stream(connection: Arc<dyn ClassicConnection>, sink: Arc<dyn InboundSink>) {
    let mut buffer = [0; 8192];
    loop {
        match connection.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) if n <= buffer.len() => sink.push_data(&buffer[..n]),
            Ok(_) => {
                sink.report_error(Error::new(
                    ErrorCode::Internal,
                    "Invalid stream read length",
                ));
                break;
            }
            Err(error) => {
                #[cfg(target_env = "ohos")]
                if error.code() == ErrorCode::Disconnected {
                    sink.disconnect(
                        allblue_core::DisconnectReason::new(
                            allblue_core::DisconnectKind::BluetoothLinkLost,
                        )
                        .with_error(error),
                    );
                    return;
                }
                sink.report_error(error);
                break;
            }
        }
    }
    sink.notify_state_changed(ConnectionState::Disconnected);
}

impl RawDriver for ClassicChannelDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Classic)
    }
    fn max_packet_size(&self) -> usize {
        64 * 1024
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(Error::disconnected)?;
        connection.write(bytes)
    }
    fn close(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        connection.map_or(Ok(()), |c| c.close())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
