//! Local USB/IP exports and RAII attachment to the Linux virtual host controller.
pub use super::usbip_peripheral::UsbPeripheral;
use super::usbip_wire as wire;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const CONTROLLER: &str = "/sys/devices/platform/vhci_hcd.0";
struct Export {
    twin: Arc<Mutex<UsbPeripheral>>,
    imported: AtomicBool,
}
struct Lease<'a>(&'a AtomicBool);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
fn serve(mut s: TcpStream, devices: &[Export]) -> io::Result<()> {
    let mut h = [0; 8];
    s.read_exact(&mut h)?;
    if h[..2] != wire::VERSION.to_be_bytes() || h[4..] != [0; 4] {
        return Err(wire::invalid());
    }
    match u16::from_be_bytes([h[2], h[3]]) {
        wire::DEVLIST => {
            let mut list = wire::common(5, 0);
            list.extend((devices.len() as u32).to_be_bytes());
            for (i, d) in devices.iter().enumerate() {
                let t = d
                    .twin
                    .lock()
                    .map_err(|_| io::Error::other("USB lock poisoned"))?;
                list.extend(wire::record(i, &t, true));
            }
            s.write_all(&list)?;
            s.shutdown(Shutdown::Write)
        }
        wire::IMPORT => {
            let mut id = [0; 32];
            s.read_exact(&mut id)?;
            let Some((i, d)) = devices
                .iter()
                .enumerate()
                .find(|(i, _)| wire::busid(*i) == id)
            else {
                return s.write_all(&wire::common(3, 4));
            };
            if d.imported.swap(true, Ordering::AcqRel) {
                return s.write_all(&wire::common(3, 2));
            }
            let _lease = Lease(&d.imported);
            let mut reply = wire::common(3, 0);
            {
                let t = d
                    .twin
                    .lock()
                    .map_err(|_| io::Error::other("USB lock poisoned"))?;
                reply.extend(wire::record(i, &t, false));
            }
            s.write_all(&reply)?;
            wire::transfers(s, (1 << 16) | (i as u32 + 1), &d.twin)
        }
        _ => Err(wire::invalid()),
    }
}

pub struct UsbIpServer {
    addr: SocketAddr,
    devices: Arc<Vec<Export>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl UsbIpServer {
    pub fn start(devices: Vec<UsbPeripheral>) -> io::Result<Self> {
        if devices.is_empty() || devices.len() > u16::MAX as usize {
            return Err(wire::invalid());
        }
        let devices = Arc::new(
            devices
                .into_iter()
                .map(|t| Export {
                    twin: Arc::new(Mutex::new(t)),
                    imported: AtomicBool::new(false),
                })
                .collect::<Vec<_>>(),
        );
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let exported = devices.clone();
        let worker = thread::Builder::new().name("usbip".into()).spawn(move || {
            let mut clients: Vec<(TcpStream, JoinHandle<()>)> = Vec::new();
            for socket in listener.incoming() {
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                clients.retain(|(_, handle)| !handle.is_finished());
                let s = socket?;
                s.set_nodelay(true)?;
                let saved = s.try_clone()?;
                let exported = exported.clone();
                clients.push((
                    saved,
                    thread::spawn(move || {
                        let _ = serve(s, &exported);
                    }),
                ));
            }
            for (s, _) in &clients {
                let _ = s.shutdown(Shutdown::Both);
            }
            for (_, handle) in clients {
                let _ = handle.join();
            }
            Ok(())
        })?;
        Ok(Self {
            addr,
            devices,
            stop,
            worker: Some(worker),
        })
    }
    pub fn address(&self) -> SocketAddr {
        self.addr
    }
    pub fn attach(&self, index: usize) -> io::Result<UsbIpPort<'_>> {
        let d = self.devices.get(index).ok_or_else(wire::invalid)?;
        let twin = d
            .twin
            .lock()
            .map_err(|_| io::Error::other("USB lock poisoned"))?;
        let serial = twin.identity().serial_number.clone();
        let speed = wire::speed(&twin);
        drop(twin);
        let ctrl = Path::new(CONTROLLER);
        let mut s = TcpStream::connect(self.addr)?;
        s.set_nodelay(true)?;
        let mut import = wire::common(wire::IMPORT, 0);
        import.extend(wire::busid(index));
        s.write_all(&import)?;
        let mut h = [0; 8];
        s.read_exact(&mut h)?;
        if h.as_slice() != wire::common(3, 0) {
            return Err(io::Error::other("USB/IP import rejected"));
        }
        let mut record = [0; 312];
        s.read_exact(&mut record)?;
        let fd = s.as_raw_fd();
        let devid = (1 << 16) | (index as u32 + 1);
        static PORT_SELECTION: Mutex<()> = Mutex::new(());
        let _selection = PORT_SELECTION
            .lock()
            .map_err(|_| io::Error::other("VHCI port selection poisoned"))?;
        for line in fs::read_to_string(ctrl.join("status"))?.lines().skip(1) {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.first() != Some(&"hs")
                || fields.get(2).and_then(|v| v.parse::<u32>().ok()) != Some(4)
            {
                continue;
            }
            let port = fields[1].parse::<u32>().map_err(|_| wire::invalid())?;
            match fs::write(ctrl.join("attach"), format!("{port} {fd} {devid} {speed}")) {
                Ok(()) => {
                    return Ok(UsbIpPort {
                        port,
                        serial,
                        socket: Some(s),
                        _server: self,
                    })
                }
                Err(e) if e.raw_os_error() == Some(16) => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no free high-speed VHCI port"))
    }
}
impl Drop for UsbIpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub struct UsbIpPort<'a> {
    _server: &'a UsbIpServer,
    port: u32,
    serial: String,
    socket: Option<TcpStream>,
}
impl UsbIpPort<'_> {
    pub fn disconnect(&mut self) -> io::Result<()> {
        if let Some(socket) = &self.socket {
            socket.shutdown(Shutdown::Both)?;
        }
        self.socket.take();
        Ok(())
    }
    pub fn wait_usbfs(&self, timeout: Duration) -> io::Result<PathBuf> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            for entry in fs::read_dir("/sys/bus/usb/devices")? {
                let path = entry?.path();
                if fs::read_to_string(path.join("serial"))
                    .is_ok_and(|s| s.trim_end() == self.serial)
                {
                    let number = |name| -> io::Result<u32> {
                        fs::read_to_string(path.join(name))?
                            .trim()
                            .parse()
                            .map_err(|_| wire::invalid())
                    };
                    let file = PathBuf::from(format!(
                        "/dev/bus/usb/{:03}/{:03}",
                        number("busnum")?,
                        number("devnum")?
                    ));
                    if file.exists() {
                        return Ok(file);
                    }
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("USB device {} did not enumerate", self.serial),
        ))
    }
}
impl Drop for UsbIpPort<'_> {
    fn drop(&mut self) {
        // An abrupt socket shutdown already returns the port to VHCI.
        if self.socket.is_some() {
            let _ = fs::write(Path::new(CONTROLLER).join("detach"), self.port.to_string());
        }
    }
}
