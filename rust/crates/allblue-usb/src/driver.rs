#![forbid(unsafe_code)]

#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    windows
))]
use crate::backend::LibusbBackend;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android",
    target_env = "ohos",
    windows
))]
use crate::UsbBackend;
use crate::UsbEndpoint;
use allblue_core::{
    ALLBlueDevice, Channel, DiscoveryBackend, DiscoverySink, Error, InboundSink, RawDriver, Result,
    Transport,
};
use std::{
    any::Any,
    sync::{Arc, Mutex},
};

#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android",
    target_os = "macos",
    windows
))]
pub(crate) mod reply;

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

pub(crate) fn device_removed(sink: &dyn InboundSink, error: Error) {
    sink.disconnect(
        allblue_core::DisconnectReason::new(allblue_core::DisconnectKind::DeviceRemoved)
            .with_error(error),
    );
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
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    if endpoint.android_fd.is_some() {
        return UsbChannelDriver::open_with(endpoint, |endpoint, sink| {
            let device = crate::backend::android_fd::Device::open(endpoint, |_, _, _| true)?;
            let (stream, _) = device.start(sink.clone(), move |data| sink.push_data(data))?;
            Ok(stream)
        });
    }
    match endpoint.backend {
        #[cfg(target_env = "ohos")]
        UsbBackend::Auto => UsbChannelDriver::open(&crate::backend::ohos::OhosUsbBackend, endpoint),
        #[cfg(target_os = "android")]
        UsbBackend::Auto => {
            UsbChannelDriver::open(&crate::backend::android_host::AndroidUsbBackend, endpoint)
        }
        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "macos",
            windows
        ))]
        UsbBackend::Libusb => UsbChannelDriver::open(&LibusbBackend, endpoint),
        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "macos",
            windows
        ))]
        UsbBackend::WinUsb => UsbChannelDriver::open(&crate::backend::NativeUsbBackend, endpoint),
        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "macos"
        ))]
        UsbBackend::Auto => UsbChannelDriver::open(&crate::backend::NativeUsbBackend, endpoint),
        #[cfg(windows)]
        UsbBackend::Auto => UsbChannelDriver::open(&crate::backend::WindowsAutoBackend, endpoint),
        #[cfg(windows)]
        UsbBackend::UsbPrint => {
            UsbChannelDriver::open(&crate::backend::WindowsUsbPrintDriver, endpoint)
        }
        #[cfg(not(windows))]
        _ => Err(Error::new(
            allblue_core::ErrorCode::Unsupported,
            if cfg!(target_os = "ios") {
                "USB transport is unsupported on iOS"
            } else {
                "USB backend unavailable on this target"
            },
        )),
    }
}

impl UsbChannelDriver {
    pub fn open(backend: &dyn UsbTransportBackend, endpoint: UsbEndpoint) -> Result<Channel> {
        Self::open_with(endpoint, |ep, sink| backend.connect(ep, sink))
    }

    fn open_with(
        endpoint: UsbEndpoint,
        connect: impl FnOnce(&UsbEndpoint, Arc<dyn InboundSink>) -> Result<Arc<dyn UsbConnection>>,
    ) -> Result<Channel> {
        endpoint.validate()?;
        Channel::open_with(endpoint.channel.clone(), |sink| {
            let connection = connect(&endpoint, sink.clone())?;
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

#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    windows
))]
pub(crate) mod desktop {
    use super::reply;
    use allblue_core::{spawn_worker, DiscoveryBackend, Error, ErrorCode, Result};
    use async_channel::Receiver;
    use futures_lite::future;
    use std::{
        future::Future,
        sync::{mpsc::RecvTimeoutError, Mutex},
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
        let (tx, rx) = reply::channel();
        spawn_worker(Some("usb-open"), Box::new(move || tx.send(claim()))).map_err(io_error)?;
        rx.recv_timeout(timeout).map_err(|e| match e {
            RecvTimeoutError::Timeout => Error::new(ErrorCode::Timeout, "USB open timed out"),
            RecvTimeoutError::Disconnected => {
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
        let message = if cfg!(all(target_os = "linux", not(target_env = "ohos")))
            && code == ErrorCode::Permission
        {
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
            let thread = spawn_worker(Some(name), Box::new(move || work(rx))).map_err(io_error)?;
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

#[cfg(all(
    test,
    any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        windows
    )
))]
mod tests {
    use super::desktop::{claim_with_timeout, until_stopped, Worker};
    use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
    use futures_lite::future;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn immediate_claim_returns_the_worker_result() -> Result<()> {
        assert_eq!(claim_with_timeout(Duration::from_secs(2), || Ok(42))?, 42);
        Ok(())
    }

    #[test]
    fn worker_exit_without_reply_preserves_the_internal_error() {
        let result = claim_with_timeout(Duration::from_secs(2), || -> Result<()> {
            panic!("test worker exits before sending a reply");
        });
        let error = result.err();
        assert_eq!(error.as_ref().map(Error::code), Some(ErrorCode::Internal));
        assert_eq!(
            error.as_ref().map(Error::message),
            Some("USB open worker stopped")
        );
    }

    #[test]
    fn a_timed_out_claim_drops_the_late_result_on_the_worker() {
        struct Claim(mpsc::SyncSender<std::thread::ThreadId>);

        impl Drop for Claim {
            fn drop(&mut self) {
                let _ = self.0.try_send(std::thread::current().id());
            }
        }

        let (entered, entered_rx) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let (destroyed, destroyed_rx) = mpsc::sync_channel(2);
        let result = claim_with_timeout(Duration::from_millis(30), move || {
            entered
                .send(std::thread::current().id())
                .map_err(|_| Error::disconnected())?;
            release_rx.recv().map_err(|_| Error::disconnected())?;
            Ok(Claim(destroyed))
        });
        let error = result.err();
        assert_eq!(error.as_ref().map(Error::code), Some(ErrorCode::Timeout));
        assert_eq!(
            error.as_ref().map(Error::message),
            Some("USB open timed out")
        );
        let worker = entered_rx.recv_timeout(Duration::from_secs(2));
        assert!(worker.is_ok());
        assert!(release.send(()).is_ok());
        assert_eq!(destroyed_rx.recv_timeout(Duration::from_secs(2)), worker);
        assert_eq!(
            destroyed_rx.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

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

#[cfg(windows)]
pub(crate) mod printer_stream {
    use crate::UsbConnection;
    use allblue_core::{ConnectionState, Error, ErrorCode, InboundSink, Result};
    use allblue_pal::{
        windows::{CancelToken, Win32OverlappedStream},
        PalError,
    };
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        thread::{self, JoinHandle},
        time::Duration,
    };
    use windows_sys::Win32::Foundation::{
        ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE,
        ERROR_OPERATION_ABORTED, ERROR_TIMEOUT,
    };

    struct Io {
        stream: Win32OverlappedStream,
        cancel: CancelToken,
        closed: AtomicBool,
        wrote: AtomicBool,
    }

    struct Connection {
        io: Arc<Io>,
        reader: Mutex<Option<JoinHandle<()>>>,
        wake: thread::Thread,
        timeout: Duration,
    }

    fn transfer_error(error: PalError) -> Error {
        let Some(n) = error.os_code else {
            return Error::new(ErrorCode::Io, error.to_string());
        };
        let code = match n as u32 {
            ERROR_OPERATION_ABORTED
            | ERROR_DEVICE_NOT_CONNECTED
            | ERROR_FILE_NOT_FOUND
            | ERROR_GEN_FAILURE
            | ERROR_BAD_COMMAND => ErrorCode::Disconnected,
            ERROR_TIMEOUT => ErrorCode::Timeout,
            _ => ErrorCode::Io,
        };
        Error::new(code, error.to_string()).with_os_error(n)
    }

    pub(crate) fn connect(
        stream: Win32OverlappedStream,
        sink: Arc<dyn InboundSink>,
        timeout: Duration,
    ) -> Result<Arc<dyn UsbConnection>> {
        let io = Arc::new(Io {
            stream,
            cancel: CancelToken::new().map_err(transfer_error)?,
            closed: AtomicBool::new(false),
            wrote: AtomicBool::new(false),
        });
        let input = io.clone();
        let reader = thread::Builder::new()
            .name("usbprint-in".into())
            .spawn(move || input.read(sink.as_ref()))
            .map_err(super::desktop::io_error)?;
        let wake = reader.thread().clone();
        Ok(Arc::new(Connection {
            io,
            reader: Mutex::new(Some(reader)),
            wake,
            timeout,
        }))
    }

    impl Io {
        fn read(&self, sink: &dyn InboundSink) {
            let mut buf = [0; 16 * 1024];
            let mut backoff = 0;
            while !self.closed.load(Ordering::Acquire) {
                match self.stream.read(&mut buf, &self.cancel, None) {
                    Ok(0) => {
                        if self.wrote.swap(false, Ordering::AcqRel) {
                            backoff = 0;
                        }
                        backoff = (backoff + 1).min(5);
                        thread::park_timeout(Duration::from_millis(backoff));
                    }
                    Ok(n) => {
                        backoff = 0;
                        sink.push_data(&buf[..n]);
                    }
                    Err(e) if e.os_code == Some(ERROR_OPERATION_ABORTED as i32) => break,
                    Err(e) => {
                        let err = transfer_error(e);
                        if !self.closed.swap(true, Ordering::AcqRel) {
                            let _ = self.cancel.cancel();
                            if err.os_error() == Some(ERROR_DEVICE_NOT_CONNECTED as i32) {
                                super::device_removed(sink, err);
                            } else if err.code() == ErrorCode::Disconnected {
                                sink.notify_state_changed(ConnectionState::Disconnected);
                            } else {
                                sink.report_error(err);
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    impl UsbConnection for Connection {
        fn max_packet_size(&self) -> usize {
            64 * 1024
        }

        fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
            if self.io.closed.load(Ordering::Acquire) {
                return Err(Error::disconnected());
            }
            let bytes = &bytes[..bytes.len().min(self.max_packet_size())];
            let n = self
                .io
                .stream
                .write(bytes, &self.io.cancel, Some(self.timeout))
                .map_err(transfer_error)?;
            self.io.wrote.store(true, Ordering::Release);
            self.wake.unpark();
            Ok(n)
        }

        fn close(&self) -> Result<()> {
            self.io.closed.store(true, Ordering::Release);
            self.io.cancel.cancel().map_err(transfer_error)?;
            self.wake.unpark();
            let join = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(join) = join {
                if join.thread().id() != thread::current().id() {
                    let _ = join.join();
                }
            }
            Ok(())
        }
    }

    impl Drop for Connection {
        fn drop(&mut self) {
            let _ = self.close();
        }
    }
}
