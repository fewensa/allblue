#![forbid(unsafe_code)]
use crate::SerialEndpoint;
use allblue_core::{
    ALLBlueDevice, Channel, ConnectionState, DiscoveryBackend, DiscoverySink, Error, ErrorCode,
    InboundSink, RawDriver, Result, Transport, WriteCancellation, WriteCapabilities,
};
use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

pub trait SerialBackend: Send + Sync {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>>;
    /// Emit the initial snapshot and subsequent arrivals until stopped.
    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>;
    /// Return a live port with inbound delivery already armed.
    fn open_port(
        &self,
        endpoint: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialPortIo>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputLine {
    Dtr,
    Rts,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputLine {
    Cts,
    Dsr,
    Dcd,
    Ri,
}

pub trait SerialPortIo: Send + Sync {
    fn is_write_ready(&self) -> bool;
    fn write_packet(&self, bytes: &[u8]) -> Result<usize>;
    fn write_capabilities(&self) -> WriteCapabilities {
        WriteCapabilities::default()
    }
    fn write_packet_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        _submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancel.check()?;
        self.write_packet(bytes)
    }
    fn close(&self) -> Result<()>;
    fn set_line(&self, _line: OutputLine, _enabled: bool) -> Result<()> {
        Err(unsupported())
    }
    fn line(&self, _line: InputLine) -> Result<bool> {
        Err(unsupported())
    }
    fn send_break(&self) -> Result<()> {
        Err(unsupported())
    }
    fn flush(&self) -> Result<()>;
}
pub use SerialPortIo as SerialConnection;

fn unsupported() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "Port does not support modem control",
    )
}

/// Blocking, full-duplex primitives used by the desktop and loopback backends.
pub(crate) trait Duplex: Send + Sync {
    fn read(&self, bytes: &mut [u8]) -> Result<usize>;
    fn write(&self, bytes: &[u8]) -> Result<usize>;
    fn write_capabilities(&self) -> WriteCapabilities {
        WriteCapabilities::default()
    }
    fn write_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        _submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancel.check()?;
        self.write(bytes)
    }
    /// Sticky cancellation must interrupt pending and future reads and writes.
    fn cancel(&self) -> Result<()>;
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()>;
    fn line(&self, line: InputLine) -> Result<bool>;
    fn send_break(&self) -> Result<()>;
    fn flush(&self) -> Result<()>;
}

struct Active {
    io: Arc<dyn Duplex>,
    reader: JoinHandle<()>,
}
struct ReaderPort {
    active: Mutex<Option<Active>>,
    capabilities: WriteCapabilities,
}

pub(crate) fn start_reader(
    io: Arc<dyn Duplex>,
    sink: Arc<dyn InboundSink>,
) -> Result<Arc<dyn SerialPortIo>> {
    let input = io.clone();
    let reader = thread::Builder::new()
        .name("serial-read".into())
        .spawn(move || {
            let mut bytes = [0; 4096];
            loop {
                match input.read(&mut bytes) {
                    Ok(n) if (1..=bytes.len()).contains(&n) => sink.push_data(&bytes[..n]),
                    Err(e) => {
                        sink.report_error(e);
                        break;
                    }
                    Ok(_) => break,
                }
            }
            sink.notify_state_changed(ConnectionState::Disconnected);
        })
        .map_err(io_error)?;
    Ok(Arc::new(ReaderPort {
        capabilities: io.write_capabilities(),
        active: Mutex::new(Some(Active { io, reader })),
    }))
}
impl ReaderPort {
    fn io(&self) -> Result<Arc<dyn Duplex>> {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|p| p.io.clone())
            .ok_or_else(Error::disconnected)
    }
}
impl SerialPortIo for ReaderPort {
    fn is_write_ready(&self) -> bool {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.io()?.write(bytes)
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        self.capabilities
    }
    fn write_packet_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.io()?.write_tracked(bytes, cancel, submitted)
    }
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        self.io()?.set_line(line, enabled)
    }
    fn line(&self, line: InputLine) -> Result<bool> {
        self.io()?.line(line)
    }
    fn send_break(&self) -> Result<()> {
        self.io()?.send_break()
    }
    fn flush(&self) -> Result<()> {
        self.io()?.flush()
    }
    fn close(&self) -> Result<()> {
        let active = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(port) = active {
            port.io.cancel()?;
            // Link loss or a user callback can close the channel on this reader.
            if port.reader.thread().id() != thread::current().id() {
                port.reader
                    .join()
                    .map_err(|_| Error::new(ErrorCode::Internal, "Serial reader panicked"))?;
            }
        }
        Ok(())
    }
}
impl Drop for ReaderPort {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub struct SerialChannelDriver {
    port: Arc<dyn SerialPortIo>,
}
impl SerialChannelDriver {
    pub fn open(backend: &dyn SerialBackend, endpoint: SerialEndpoint) -> Result<Channel> {
        if (endpoint.path.is_empty() && endpoint.android_fd.is_none())
            || endpoint.baud_rate == 0
            || endpoint.android_fd.is_some_and(|fd| fd < 0)
        {
            return Err(Error::new(ErrorCode::InvalidArg, "Invalid serial endpoint"));
        }
        Channel::open_with(endpoint.channel.clone(), |sink| {
            Ok(Box::new(Self {
                port: backend.open_port(&endpoint, sink)?,
            }))
        })
    }
    pub fn set_dtr(&self, enabled: bool) -> Result<()> {
        self.port.set_line(OutputLine::Dtr, enabled)
    }
    pub fn set_rts(&self, enabled: bool) -> Result<()> {
        self.port.set_line(OutputLine::Rts, enabled)
    }
    pub fn cts(&self) -> Result<bool> {
        self.port.line(InputLine::Cts)
    }
    pub fn dsr(&self) -> Result<bool> {
        self.port.line(InputLine::Dsr)
    }
    pub fn dcd(&self) -> Result<bool> {
        self.port.line(InputLine::Dcd)
    }
    pub fn ri(&self) -> Result<bool> {
        self.port.line(InputLine::Ri)
    }
    pub fn send_break(&self) -> Result<()> {
        self.port.send_break()
    }
    pub fn flush(&self) -> Result<()> {
        self.port.flush()
    }
}
impl RawDriver for SerialChannelDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Serial)
    }
    fn max_packet_size(&self) -> usize {
        4096
    }
    fn is_write_ready(&self) -> bool {
        self.port.is_write_ready()
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.port.write_packet(bytes)
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        self.port.write_capabilities()
    }
    fn write_packet_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.port.write_packet_tracked(bytes, cancel, submitted)
    }
    fn close(&self) -> Result<()> {
        self.port.close()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) fn io_error(err: std::io::Error) -> Error {
    use std::io::ErrorKind;
    let code = match err.kind() {
        ErrorKind::NotFound => ErrorCode::NotFound,
        ErrorKind::PermissionDenied => ErrorCode::Permission,
        ErrorKind::ResourceBusy => ErrorCode::Busy,
        ErrorKind::InvalidInput => ErrorCode::InvalidArg,
        ErrorKind::TimedOut => ErrorCode::Timeout,
        ErrorKind::BrokenPipe | ErrorKind::NotConnected => ErrorCode::Disconnected,
        _ => ErrorCode::Io,
    };
    let error = Error::new(code, err.to_string());
    match err.raw_os_error() {
        Some(n) => error.with_os_error(n),
        None => error,
    }
}
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android",
    target_os = "macos",
    windows
))]
pub(crate) fn pal_error(err: allblue_pal::PalError) -> Error {
    match err.os_code {
        Some(n) => io_error(std::io::Error::from_raw_os_error(n)),
        None => Error::new(ErrorCode::Io, err.context),
    }
}

#[cfg(target_os = "android")]
pub fn serial_backend(endpoint: &SerialEndpoint) -> &'static dyn SerialBackend {
    if crate::backend::android_usb_serial::is_host_endpoint(endpoint) {
        &crate::backend::AndroidUsbSerialBackend
    } else {
        &crate::backend::UnixTermiosBackend
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub fn serial_backend(endpoint: &SerialEndpoint) -> &'static dyn SerialBackend {
    if endpoint.android_fd.is_some() {
        &crate::backend::AndroidUsbSerialBackend
    } else {
        &crate::backend::UnixTermiosBackend
    }
}
