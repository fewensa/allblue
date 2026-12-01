use crate::{backend::LibusbBackend, UsbBackend, UsbEndpoint};
use allblue_core::{
    ALLBlueDevice, Channel, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink,
    RawDriver, Result, Transport,
};
use std::{
    any::Any,
    sync::{Arc, Mutex},
};

/// A scan publishes the initial snapshot and subsequent arrivals. Each open
/// starts inbound delivery immediately and owns its claimed interface.
pub trait UsbTransportBackend: Send + Sync {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>>;
    fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>;
    fn connect(
        &self,
        endpoint: &UsbEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn UsbConnection>>;
}

pub trait UsbConnection: Send + Sync {
    /// Largest single bulk transfer accepted by this backend.
    fn max_packet_size(&self) -> usize;
    fn write_packet(&self, bytes: &[u8]) -> Result<usize>;
    /// Interrupt pending I/O. May be called from an inbound callback.
    fn close(&self) -> Result<()>;
}

pub struct UsbChannelDriver {
    connection: Mutex<Option<Arc<dyn UsbConnection>>>,
    max_packet_size: usize,
    sink: Arc<dyn InboundSink>,
}

pub fn open_usb(endpoint: UsbEndpoint) -> Result<Channel> {
    match endpoint.backend {
        UsbBackend::Libusb => UsbChannelDriver::open(&LibusbBackend, endpoint),
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        UsbBackend::WinUsb | UsbBackend::Auto => {
            UsbChannelDriver::open(&crate::backend::NativeUsbBackend, endpoint)
        }
        _ => Err(Error::new(
            ErrorCode::Unsupported,
            "USB backend unavailable on this target",
        )),
    }
}

impl UsbChannelDriver {
    pub fn open(backend: &dyn UsbTransportBackend, endpoint: UsbEndpoint) -> Result<Channel> {
        endpoint.validate()?;
        Channel::open_with(endpoint.channel.clone(), |sink| {
            let connection = backend.connect(&endpoint, sink.clone())?;
            Ok(Box::new(Self {
                max_packet_size: connection.max_packet_size(),
                connection: Mutex::new(Some(connection)),
                sink,
            }))
        })
    }
}

impl RawDriver for UsbChannelDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Usb)
    }
    fn max_packet_size(&self) -> usize {
        self.max_packet_size
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(Error::disconnected)?;
        let result = connection.write_packet(bytes);
        if let Err(e) = &result {
            self.sink.report_error(e.clone());
        }
        result
    }
    fn close(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        connection.map_or(Ok(()), |c| c.close())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) mod desktop {
    use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
    use async_channel::Receiver;
    use futures_lite::future;
    use std::{
        future::Future,
        sync::{mpsc, Mutex},
        thread,
        time::Duration,
    };

    /// The OS enumeration and claim APIs are synchronous. If the caller times
    /// out, the worker drops any late claim before a reader can be started.
    pub fn claim_with_timeout<T: Send + 'static>(
        timeout: Duration,
        claim: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        if timeout.is_zero() {
            return Err(Error::new(ErrorCode::Timeout, "USB open timed out"));
        }
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("usb-open".into())
            .spawn(move || {
                let _ = tx.send(claim());
            })
            .map_err(io_error)?;
        rx.recv_timeout(timeout).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => Error::new(ErrorCode::Timeout, "USB open timed out"),
            mpsc::RecvTimeoutError::Disconnected => {
                Error::new(ErrorCode::Internal, "USB open worker stopped")
            }
        })?
    }

    pub fn io_error(err: std::io::Error) -> Error {
        use std::io::ErrorKind;
        let code = match err.kind() {
            ErrorKind::PermissionDenied => ErrorCode::Permission,
            ErrorKind::NotFound => ErrorCode::NotFound,
            ErrorKind::ResourceBusy => ErrorCode::Busy,
            ErrorKind::NotConnected => ErrorCode::Disconnected,
            _ => ErrorCode::Io,
        };
        let message = if cfg!(target_os = "linux") && code == ErrorCode::Permission {
            format!("{err}; check USB device permissions and udev rules")
        } else {
            err.to_string()
        };
        let error = Error::new(code, message);
        match err.raw_os_error() {
            Some(n) => error.with_os_error(n),
            None => error,
        }
    }

    pub struct Worker {
        stop: async_channel::Sender<()>,
        cancelled: Receiver<()>,
        thread: Mutex<Option<thread::JoinHandle<()>>>,
    }

    impl Worker {
        pub fn cancellation(&self) -> &Receiver<()> {
            &self.cancelled
        }
        pub fn start(name: &str, work: impl FnOnce(Receiver<()>) + Send + 'static) -> Result<Self> {
            let (stop, rx) = async_channel::bounded(1);
            let cancelled = rx.clone();
            let thread = thread::Builder::new()
                .name(name.into())
                .spawn(move || work(rx))
                .map_err(io_error)?;
            Ok(Self {
                stop,
                cancelled,
                thread: Mutex::new(Some(thread)),
            })
        }
    }

    impl DiscoveryBackend for Worker {
        fn stop(&self) {
            self.stop.close();
            let join = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(join) = join {
                if join.thread().id() != thread::current().id() {
                    let _ = join.join();
                }
            }
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub async fn until_stopped<T>(
        stop: &Receiver<()>,
        operation: impl Future<Output = T>,
    ) -> Option<T> {
        future::or(
            async {
                let _ = stop.recv().await;
                None
            },
            async { Some(operation.await) },
        )
        .await
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use super::desktop::{until_stopped, Worker};
    use allblue_core::{DiscoveryBackend, Result};
    use futures_lite::future;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn closing_wakes_all_pending_native_operations() -> Result<()> {
        let (ready, started) = mpsc::channel();
        let worker = Worker::start("usb-test-in", move |stop| {
            assert!(ready.send(()).is_ok());
            assert!(future::block_on(until_stopped(&stop, future::pending::<()>())).is_none());
        })?;
        let (finished, writes) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let completed = future::block_on(until_stopped(
                    worker.cancellation(),
                    future::pending::<()>(),
                ));
                assert!(finished.send(completed).is_ok());
            });
            assert!(started.recv_timeout(Duration::from_secs(1)).is_ok());
            assert_eq!(
                writes.recv_timeout(Duration::from_millis(5)),
                Err(mpsc::RecvTimeoutError::Timeout)
            );
            worker.stop();
            assert_eq!(writes.recv_timeout(Duration::from_millis(20)), Ok(None));
        });
        worker.stop();
        Ok(())
    }
}
