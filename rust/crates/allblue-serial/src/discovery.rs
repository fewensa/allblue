#![forbid(unsafe_code)]
use crate::{SerialBackend, SerialEndpoint};
use allblue_core::{
    ALLBlueDevice, DeviceDetail, DeviceWatcher, DiscoverySink, Error, ErrorCode, Result,
    SerialDetail, Transport,
};
use std::sync::Arc;

pub(crate) fn device(mut detail: SerialDetail) -> ALLBlueDevice {
    detail.serial_number = detail
        .serial_number
        .and_then(allblue_core::sanitize_device_text);
    ALLBlueDevice {
        id: detail.path.clone(),
        name: std::path::Path::new(&detail.path)
            .file_name()
            .and_then(|n| allblue_core::sanitize_device_text(n.to_string_lossy().into_owned())),
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(detail),
    }
}
pub trait SerialDeviceExt {
    fn to_endpoint(&self) -> Result<SerialEndpoint>;
}
impl SerialDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<SerialEndpoint> {
        if let (Transport::Serial, DeviceDetail::Serial(port)) = (self.transport, &self.detail) {
            return Ok(SerialEndpoint {
                vid: port.vid,
                pid: port.pid,
                ..SerialEndpoint::new(&port.path)
            });
        }
        Err(Error::new(
            ErrorCode::InvalidArg,
            "Device is not a serial port",
        ))
    }
}
pub type DeviceFilter = Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>;

pub fn devices_with_backend(
    backend: &dyn SerialBackend,
    filter: Option<DeviceFilter>,
) -> Result<Vec<ALLBlueDevice>> {
    Ok(backend
        .list_ports()?
        .into_iter()
        .filter(|d| filter.as_ref().is_none_or(|f| f(d)))
        .collect())
}

#[cfg(any(
    windows,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android",
    target_env = "ohos"
))]
fn platform_backend() -> &'static dyn SerialBackend {
    #[cfg(windows)]
    {
        &crate::backend::WindowsComBackend
    }
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos"
    ))]
    {
        &crate::backend::UnixTermiosBackend
    }
    #[cfg(target_env = "ohos")]
    {
        &crate::backend::ohos::OhosSerialBackend
    }
    #[cfg(target_os = "android")]
    {
        &crate::backend::AndroidUsbSerialBackend
    }
}

pub fn devices(filter: Option<DeviceFilter>) -> Result<Vec<ALLBlueDevice>> {
    #[cfg(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    ))]
    {
        devices_with_backend(platform_backend(), filter)
    }
    #[cfg(not(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    )))]
    {
        let _ = filter;
        Err(Error::new(
            ErrorCode::Unsupported,
            "No native serial discovery",
        ))
    }
}
pub fn discover(filter: Option<DeviceFilter>) -> Result<DeviceWatcher> {
    #[cfg(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    ))]
    {
        discover_with_backend(platform_backend(), filter)
    }
    #[cfg(not(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    )))]
    {
        let _ = filter;
        Err(Error::new(
            ErrorCode::Unsupported,
            "No native serial discovery",
        ))
    }
}
struct Filter {
    sink: Arc<dyn DiscoverySink>,
    predicate: DeviceFilter,
}
impl DiscoverySink for Filter {
    fn push_device(&self, d: ALLBlueDevice) {
        if (self.predicate)(&d) {
            self.sink.push_device(d);
        }
    }
    fn report_error(&self, error: Error) {
        self.sink.report_error(error);
    }
}

pub fn discover_with_backend(
    backend: &dyn SerialBackend,
    filter: Option<DeviceFilter>,
) -> Result<DeviceWatcher> {
    DeviceWatcher::open(256, None, |sink| {
        let sink: Arc<dyn DiscoverySink> = match filter {
            Some(predicate) => Arc::new(Filter { sink, predicate }),
            None => sink,
        };
        backend.watch_ports(sink)
    })
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn native_devices() -> Result<Vec<ALLBlueDevice>> {
    let ports =
        serialport::available_ports().map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    Ok(ports
        .into_iter()
        .filter(|p| !cfg!(target_os = "macos") || p.port_name.starts_with("/dev/cu."))
        .map(|p| {
            let (vid, pid, serial_number, name) = match p.port_type {
                serialport::SerialPortType::UsbPort(usb) => {
                    (Some(usb.vid), Some(usb.pid), usb.serial_number, usb.product)
                }
                _ => (None, None, None, None),
            };
            let mut d = device(SerialDetail {
                path: p.port_name,
                vid,
                pid,
                serial_number,
            });
            d.name = name.and_then(allblue_core::sanitize_device_text).or(d.name);
            d
        })
        .collect())
}
#[cfg(any(
    windows,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
pub(crate) mod monitor {
    use super::*;
    use allblue_core::DiscoveryBackend;
    use std::{
        sync::{mpsc, Mutex, PoisonError},
        thread::{self, JoinHandle},
    };

    #[derive(Default)]
    pub(crate) struct Snapshot(Vec<ALLBlueDevice>);
    impl Snapshot {
        pub(crate) fn refresh(&mut self, sink: &dyn DiscoverySink) -> Result<()> {
            let mut current = native_devices()?;
            // Linux enumeration already returns ports in ID order.
            #[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]
            current.sort_by(|a, b| a.id.cmp(&b.id));
            // Keep the last port for each ID, as when collecting into a map.
            current.dedup_by(|later, earlier| {
                if later.id != earlier.id {
                    return false;
                }
                std::mem::swap(later, earlier);
                true
            });
            for port in &current {
                let previous = self.0.binary_search_by(|old| old.id.cmp(&port.id));
                if previous.ok().map(|i| &self.0[i]) != Some(port) {
                    sink.push_device(port.clone());
                }
            }
            self.0 = current;
            Ok(())
        }
    }

    struct Monitor {
        wake: Box<dyn Fn() + Send + Sync>,
        worker: Mutex<Option<JoinHandle<()>>>,
    }
    impl DiscoveryBackend for Monitor {
        fn stop(&self) {
            (self.wake)();
            let worker = self
                .worker
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(worker) = worker {
                if worker.thread().id() != thread::current().id() {
                    let _ = worker.join();
                }
            }
        }
    }
    impl Drop for Monitor {
        fn drop(&mut self) {
            self.stop();
        }
    }
    pub(crate) fn start(
        sink: Arc<dyn DiscoverySink>,
        wake: impl Fn() + Send + Sync + 'static,
        run: impl FnOnce(&dyn DiscoverySink, &dyn Fn()) -> Result<()> + Send + 'static,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        let (ready, started) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("serial-discovery".into())
            .spawn(move || {
                let initialized = || {
                    let _ = ready.send(Ok(()));
                };
                if let Err(e) = run(sink.as_ref(), &initialized) {
                    let _ = ready.send(Err(e.clone()));
                    sink.report_error(e);
                }
            })
            .map_err(crate::driver::io_error)?;
        started.recv().map_err(|_| {
            Error::new(
                ErrorCode::Internal,
                "Serial discovery stopped during startup",
            )
        })??;
        Ok(Box::new(Monitor {
            wake: Box::new(wake),
            worker: Mutex::new(Some(worker)),
        }))
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub(crate) fn native_devices() -> Result<Vec<ALLBlueDevice>> {
    use std::{fs, path::Path};
    fn attr(dir: &Path, name: &str) -> Option<String> {
        Some(fs::read_to_string(dir.join(name)).ok()?.trim().to_owned())
    }
    let mut ports = Vec::new();
    for entry in fs::read_dir("/sys/class/tty").map_err(crate::driver::io_error)? {
        let entry = entry.map_err(crate::driver::io_error)?;
        let Ok(device) = entry.path().join("device").canonicalize() else {
            continue;
        };
        let node = Path::new("/dev").join(entry.file_name());
        if !device.join("driver").exists() || !node.exists() {
            continue;
        }
        let mut port = SerialDetail {
            path: node.to_string_lossy().into_owned(),
            vid: None,
            pid: None,
            serial_number: None,
        };
        let mut name = None;
        for parent in device.ancestors() {
            if let (Some(vid), Some(pid)) = (attr(parent, "idVendor"), attr(parent, "idProduct")) {
                port.vid = u16::from_str_radix(&vid, 16).ok();
                port.pid = u16::from_str_radix(&pid, 16).ok();
                port.serial_number = attr(parent, "serial");
                name = attr(parent, "product");
                break;
            }
        }
        let mut port = self::device(port);
        port.name = name
            .and_then(allblue_core::sanitize_device_text)
            .or(port.name);
        ports.push(port);
    }
    ports.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(ports)
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub(crate) fn native_scan(
    sink: Arc<dyn DiscoverySink>,
) -> Result<Box<dyn allblue_core::DiscoveryBackend>> {
    use crate::driver::{io_error, pal_error};
    use allblue_pal::unix::{poll_fd_interruptible, PollOutcome, WakePipe};
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    use std::{fs::File, io::Read, os::fd::AsFd};
    let wake = Arc::new(WakePipe::new().map_err(pal_error)?);
    let cancel = wake.clone();
    monitor::start(
        sink,
        move || {
            let _ = cancel.wake();
        },
        move |sink, ready| {
            let fd = inotify::init(CreateFlags::CLOEXEC).map_err(|e| io_error(e.into()))?;
            for dir in ["/dev", "/sys/class/tty"] {
                inotify::add_watch(
                    &fd,
                    dir,
                    WatchFlags::CREATE
                        | WatchFlags::DELETE
                        | WatchFlags::MOVED_FROM
                        | WatchFlags::MOVED_TO
                        | WatchFlags::ATTRIB,
                )
                .map_err(|e| io_error(e.into()))?;
            }
            let mut events = File::from(fd);
            let mut snapshot = monitor::Snapshot::default();
            snapshot.refresh(sink)?;
            ready();
            let mut buf = [0; 8192];
            while let PollOutcome::Ready(_) =
                poll_fd_interruptible(events.as_fd(), wake.read_fd(), libc::POLLIN, None)
                    .map_err(pal_error)?
            {
                match events.read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => snapshot.refresh(sink)?,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(io_error(e)),
                }
            }
            Ok(())
        },
    )
}
#[cfg(target_os = "macos")]
pub(crate) use crate::backend::unix_termios::native_scan;
