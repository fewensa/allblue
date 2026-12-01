//! USB Host descriptors share their usbfs completion queue with every duplicate.
//! The supplying host must reserve that queue for this connection until close.
use crate::{UsbConnection, UsbEndpoint};
use allblue_core::{ConnectionState, Error, ErrorCode, InboundSink, Result};
use allblue_pal::unix::{poll_fd_interruptible, PollOutcome, WakePipe};
use std::fs::File;
use std::io;
use std::os::{
    fd::{AsFd, AsRawFd, FromRawFd},
    unix::fs::{FileExt, FileTypeExt, MetadataExt},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub use descriptors::{parse_configuration, Layout};

mod descriptors {
    #![forbid(unsafe_code)]
    use crate::{
        backend::{select_endpoints, BulkEndpoints, UsbInterface},
        UsbEndpoint,
    };
    use allblue_core::{Error, ErrorCode, Result};

    #[derive(Debug)]
    pub struct Layout {
        pub endpoints: BulkEndpoints,
        pub in_packet_size: usize,
        pub class: u8,
        pub control_interface: Option<u8>,
    }

    /// Parse one complete configuration, retaining endpoint sizes per alternate setting.
    pub fn parse_configuration(
        bytes: &[u8],
        endpoint: &UsbEndpoint,
        accept: impl Fn(&UsbInterface) -> bool,
    ) -> Result<Layout> {
        let invalid = || Error::new(ErrorCode::Io, "Malformed USB configuration");
        if bytes.len() < 9
            || bytes[0] < 9
            || bytes[1] != 2
            || usize::from(u16::from_le_bytes([bytes[2], bytes[3]])) != bytes.len()
        {
            return Err(invalid());
        }
        let mut interfaces = Vec::<UsbInterface>::new();
        let mut sizes = Vec::new();
        let mut control = Vec::new();
        let mut unions = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let len = usize::from(rest[0]);
            if len < 2 || len > rest.len() {
                return Err(invalid());
            }
            let (d, next) = rest.split_at(len);
            rest = next;
            match d[1] {
                4 if len >= 9 => {
                    interfaces.push(UsbInterface {
                        number: d[2],
                        alternate: d[3],
                        class: d[5],
                        bulk_endpoints: Vec::new(),
                    });
                    if d[5..7] == [2, 2] {
                        control.push(d[2]);
                    }
                }
                5 if len >= 7 => {
                    let i = interfaces.last_mut().ok_or_else(invalid)?;
                    if d[3] & 3 == 2 {
                        let size = u16::from_le_bytes([d[4], d[5]]) & 0x7ff;
                        if size == 0 {
                            return Err(invalid());
                        }
                        i.bulk_endpoints.push(d[2]);
                        sizes.push((i.number, i.alternate, d[2], usize::from(size)));
                    }
                }
                4 | 5 => return Err(invalid()),
                0x24 if len >= 5 && d[2] == 6 => {
                    unions.extend(d[4..].iter().map(|&data| (data, d[3])));
                }
                _ => {}
            }
        }
        let endpoints =
            select_endpoints(endpoint, interfaces.iter().filter(|i| accept(i)).cloned())?;
        let i = interfaces
            .iter()
            .find(|i| (i.number, i.alternate) == (endpoints.interface, endpoints.alternate))
            .ok_or_else(invalid)?;
        let in_packet_size = sizes
            .iter()
            .find(|&&(n, a, ep, _)| (n, a, Some(ep)) == (i.number, i.alternate, endpoints.input))
            .map_or(0, |item| item.3);
        let control_interface = unions
            .iter()
            .find(|&&(data, comm)| data == i.number && control.contains(&comm))
            .map(|pair| pair.1)
            .or(match control.as_slice() {
                [comm] if unions.is_empty() => Some(*comm),
                _ => None,
            });
        Ok(Layout {
            endpoints,
            in_packet_size,
            class: i.class,
            control_interface,
        })
    }
}

const USB: u32 = b'U' as u32;
const BUFFER: usize = 16 * 1024;
// Duplicates share one completion queue. A second reaper could consume the first one's URBs.
static ACTIVE_DEVICES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
const DISCONNECT_CLAIM: libc::Ioctl = libc::_IOR::<DisconnectClaim>(USB, 27);
const SUBMIT: libc::Ioctl = libc::_IOR::<Urb>(USB, 10);

fn io_error(e: io::Error) -> Error {
    let code = match e.raw_os_error() {
        Some(libc::EBUSY) => ErrorCode::Busy,
        Some(libc::EPERM | libc::EACCES) => ErrorCode::Permission,
        Some(libc::ENODEV | libc::ESHUTDOWN | libc::EPROTO) => ErrorCode::Disconnected,
        Some(libc::ETIMEDOUT) => ErrorCode::Timeout,
        _ => ErrorCode::Io,
    };
    Error::new(code, e.to_string()).with_os_error(e.raw_os_error().unwrap_or(0))
}
fn pal(e: allblue_pal::PalError) -> Error {
    Error::new(ErrorCode::Io, e.to_string())
}

#[repr(C)]
struct Control {
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
    timeout: u32,
    data: *mut u8,
}
#[repr(C)]
struct DisconnectClaim {
    interface: u32,
    flags: u32,
    driver: [u8; 256],
}
#[repr(C)]
#[derive(Default)]
struct Urb {
    kind: u8,
    endpoint: u8,
    status: i32,
    flags: u32,
    buffer: usize,
    length: i32,
    actual: i32,
    start: i32,
    packets: i32,
    errors: i32,
    signal: u32,
    context: usize,
}

// Each caller pairs a usbfs operation with its UAPI structure and storage lifetime.
unsafe fn ioctl<T>(file: &File, request: libc::Ioctl, arg: *mut T) -> io::Result<i32> {
    loop {
        // SAFETY: callers supply the specified live UAPI object for this usbfs request.
        let n = unsafe { libc::ioctl(file.as_raw_fd(), request, arg) };
        if n >= 0 {
            return Ok(n);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

pub struct Device {
    file: File,
    rdev: u64,
    pub vid: u16,
    pub pid: u16,
    pub revision: u16,
    pub layout: Layout,
    claims: Vec<u32>,
}
impl Device {
    pub fn open(
        endpoint: &UsbEndpoint,
        accept: impl Fn(u16, u16, &crate::backend::UsbInterface) -> bool,
    ) -> Result<Self> {
        let raw = endpoint
            .android_fd
            .filter(|n| *n >= 0)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Missing USB descriptor"))?;
        // SAFETY: fcntl checks the supplied integer in the kernel; no Rust borrow is fabricated.
        let duplicate = unsafe { libc::fcntl(raw, libc::F_DUPFD_CLOEXEC, 0) };
        if duplicate < 0 {
            return Err(io_error(io::Error::last_os_error()));
        }
        // SAFETY: successful F_DUPFD_CLOEXEC returned a newly owned descriptor.
        let file = unsafe { File::from_raw_fd(duplicate) };
        let meta = file.metadata().map_err(io_error)?;
        if !meta.file_type().is_char_device() || libc::major(meta.rdev() as _) != 189 {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Expected a USB device descriptor",
            ));
        }
        let mut head = [0; 18];
        file.read_exact_at(&mut head, 0).map_err(io_error)?;
        if head[..2] != [18, 1] {
            return Err(Error::new(ErrorCode::Io, "Invalid USB device descriptor"));
        }
        let vid = u16::from_le_bytes([head[8], head[9]]);
        let pid = u16::from_le_bytes([head[10], head[11]]);
        if (endpoint.vid != 0 && endpoint.vid != vid) || (endpoint.pid != 0 && endpoint.pid != pid)
        {
            return Err(Error::new(
                ErrorCode::NotFound,
                "USB device identity mismatch",
            ));
        }
        let mut config = [0];
        if head[17] > 1 {
            control(&file, 0x80, 8, 0, 0, &mut config, endpoint.open_timeout)?;
        }
        let mut offset = 18;
        for _ in 0..head[17] {
            let mut prefix = [0; 9];
            file.read_exact_at(&mut prefix, offset).map_err(io_error)?;
            let len = u16::from_le_bytes([prefix[2], prefix[3]]);
            if len < 9 {
                return Err(Error::new(ErrorCode::Io, "Invalid configuration length"));
            }
            if head[17] == 1 || prefix[5] == config[0] {
                let mut bytes = vec![0; usize::from(len)];
                file.read_exact_at(&mut bytes, offset).map_err(io_error)?;
                let layout = parse_configuration(&bytes, endpoint, |i| accept(vid, pid, i))?;
                let rdev = meta.rdev();
                let mut active = ACTIVE_DEVICES.lock().unwrap_or_else(|e| e.into_inner());
                if active.contains(&rdev) {
                    return Err(Error::new(ErrorCode::Busy, "USB device already open"));
                }
                active.push(rdev);
                drop(active);
                let mut device = Self {
                    rdev,
                    file,
                    vid,
                    pid,
                    revision: u16::from_le_bytes([head[12], head[13]]),
                    layout,
                    claims: Vec::new(),
                };
                let ep = device.layout.endpoints;
                device.claim(ep.interface)?;
                if ep.alternate != 0 {
                    let mut alt = [u32::from(ep.interface), u32::from(ep.alternate)];
                    // SAFETY: the two u32 fields match usbdevfs_setinterface.
                    unsafe { ioctl(&device.file, libc::_IOR::<[u32; 2]>(USB, 4), &mut alt) }
                        .map_err(io_error)?;
                }
                return Ok(device);
            }
            offset += u64::from(len);
        }
        Err(Error::new(ErrorCode::NotFound, "No active configuration"))
    }

    pub fn claim(&mut self, number: u8) -> Result<()> {
        let mut interface = u32::from(number);
        if self.claims.contains(&interface) {
            return Ok(());
        }
        let mut claim = DisconnectClaim {
            interface,
            flags: 0,
            driver: [0; 256],
        };
        // SAFETY: claim has the usbdevfs_disconnect_claim layout and lives through the call.
        let detached = unsafe { ioctl(&self.file, DISCONNECT_CLAIM, &mut claim) };
        if detached.is_err() {
            // SAFETY: CLAIMINTERFACE reads one interface number.
            unsafe { ioctl(&self.file, libc::_IOR::<u32>(USB, 15), &mut interface) }
                .map_err(io_error)?;
        }
        self.claims.push(interface);
        Ok(())
    }

    pub fn control_transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        control(&self.file, kind, request, value, index, data, timeout)
    }

    pub fn start(
        self,
        sink: Arc<dyn InboundSink>,
        mut receive: impl FnMut(&[u8]) + Send + 'static,
    ) -> Result<(Arc<dyn UsbConnection>, Arc<Self>)> {
        let device = Arc::new(self);
        let output = device.layout.endpoints.output;
        let wake = Arc::new(WakePipe::new().map_err(pal)?);
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Transfer>();
        let (incoming, delivery) = mpsc::channel::<Completion>();
        let (ready, started) = mpsc::sync_channel(1);
        let (signal, closing, recycle) = (wake.clone(), stop.clone(), tx.clone());
        // A buffer returns to usbfs only after delivery. A slow callback can hold at most four.
        let reader = thread::Builder::new()
            .name("usb-fd-in".into())
            .spawn(move || {
                let result = deliver(delivery, &closing, &mut receive, |item| {
                    if recycle.send(item).is_ok() {
                        let _ = signal.wake();
                    }
                });
                if let Err(e) = result {
                    sink.report_error(e);
                    sink.notify_state_changed(ConnectionState::Disconnected);
                }
            })
            .map_err(io_error)?;
        let (signal, closing, owner) = (wake.clone(), stop.clone(), device.clone());
        let worker = thread::Builder::new()
            .name("usb-fd".into())
            .spawn(move || {
                let mut queue = Queue {
                    device: &owner,
                    pending: Vec::new(),
                };
                let result = (|| {
                    if let Some(ep) = owner.layout.endpoints.input {
                        for _ in 0..4 {
                            queue.submit(Transfer::new(ep, vec![0; BUFFER], None))?;
                        }
                    }
                    let _ = ready.send(Ok(()));
                    let events = libc::POLLOUT | libc::POLLERR | libc::POLLHUP;
                    while !closing.load(Ordering::Acquire) {
                        let fd = owner.file.as_fd();
                        let poll = poll_fd_interruptible(fd, signal.read_fd(), events, None);
                        match poll.map_err(pal)? {
                            PollOutcome::Woken => {
                                signal.drain().map_err(pal)?;
                                for item in rx.try_iter() {
                                    queue.submit(item)?;
                                }
                            }
                            PollOutcome::Ready(flags)
                                if flags & (libc::POLLERR | libc::POLLHUP) != 0 =>
                            {
                                return Err(Error::disconnected())
                            }
                            PollOutcome::Ready(_) => {
                                if let Some(item) = queue.reap(false).map_err(io_error)? {
                                    item.complete(&incoming)?;
                                }
                            }
                            PollOutcome::TimedOut => {}
                        }
                    }
                    Ok(())
                })();
                drop(queue);
                drop(rx);
                if let Err(e) = result {
                    let _ = ready.try_send(Err(e.clone()));
                    let _ = incoming.send(Err(e));
                }
            })
            .map_err(io_error)?;
        let connection = Arc::new(Connection {
            wake,
            stop,
            tx,
            output,
            join: Mutex::new(vec![worker, reader]),
        });
        started.recv().map_err(|_| Error::disconnected())??;
        Ok((connection, device))
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        for interface in self.claims.iter_mut().rev() {
            // SAFETY: RELEASEINTERFACE reads the stored number of a successfully claimed interface.
            let _ = unsafe { ioctl(&self.file, libc::_IOR::<u32>(USB, 16), interface) };
        }
        ACTIVE_DEVICES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|id| *id != self.rdev);
    }
}

fn control(
    file: &File,
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    data: &mut [u8],
    timeout: Duration,
) -> Result<usize> {
    let length = u16::try_from(data.len())
        .map_err(|_| Error::new(ErrorCode::InvalidArg, "USB control payload too large"))?;
    let mut setup = Control {
        kind,
        request,
        value,
        index,
        length,
        timeout: timeout.as_millis().clamp(1, u128::from(u32::MAX)) as u32,
        data: data.as_mut_ptr(),
    };
    // SAFETY: setup matches usbdevfs_ctrltransfer and its entire data slice remains live until return.
    unsafe { ioctl(file, libc::_IOWR::<Control>(USB, 0), &mut setup) }
        .map(|n| n as usize)
        .map_err(io_error)
}

type Reply = mpsc::Sender<Result<usize>>;
struct Transfer {
    urb: Box<Urb>,
    bytes: Vec<u8>,
    reply: Option<Reply>,
}
impl Transfer {
    fn new(endpoint: u8, mut bytes: Vec<u8>, reply: Option<Reply>) -> Self {
        let urb = Box::new(Urb {
            kind: 3,
            endpoint,
            buffer: bytes.as_mut_ptr() as usize,
            length: bytes.len() as i32,
            ..Urb::default()
        });
        Self { urb, bytes, reply }
    }
    fn complete(mut self, incoming: &mpsc::Sender<Completion>) -> Result<()> {
        let count = usize::try_from(self.urb.actual)
            .ok()
            .filter(|n| *n <= self.bytes.len());
        let result = if self.urb.status != 0 {
            Err(io_error(io::Error::from_raw_os_error(-self.urb.status)))
        } else {
            count.ok_or_else(|| Error::new(ErrorCode::Io, "Invalid bulk completion length"))
        };
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result.clone());
            result?;
        } else {
            incoming
                .send(Ok((self, result?)))
                .map_err(|_| Error::disconnected())?;
        }
        Ok(())
    }
}
type Completion = Result<(Transfer, usize)>;
fn deliver(
    rx: mpsc::Receiver<Completion>,
    stop: &AtomicBool,
    receive: &mut impl FnMut(&[u8]),
    recycle: impl Fn(Transfer),
) -> Result<()> {
    for event in rx {
        let (item, n) = event?;
        if !stop.load(Ordering::Acquire) {
            if n > 0 {
                receive(&item.bytes[..n]);
            }
            recycle(item);
        }
    }
    Ok(())
}
struct Queue<'a> {
    device: &'a Device,
    pending: Vec<Transfer>,
}
impl Queue<'_> {
    fn submit(&mut self, mut item: Transfer) -> Result<()> {
        self.pending.reserve(1);
        // SAFETY: the boxed URB and vector allocation stay fixed until a matching reap, including on unwind.
        unsafe { ioctl(&self.device.file, SUBMIT, &raw mut *item.urb) }.map_err(io_error)?;
        self.pending.push(item);
        Ok(())
    }
    fn reap(&mut self, blocking: bool) -> io::Result<Option<Transfer>> {
        let mut ptr = std::ptr::null_mut::<Urb>();
        let cmd = libc::_IOW::<*mut Urb>(USB, if blocking { 12 } else { 13 });
        // SAFETY: REAP writes one pointer. Only an address from our submission list is consumed.
        match unsafe { ioctl(&self.device.file, cmd, &mut ptr) } {
            Ok(_) => self
                .pending
                .iter()
                .position(|t| std::ptr::eq(&raw const *t.urb, ptr))
                .map(|i| Some(self.pending.swap_remove(i)))
                .ok_or_else(|| io::Error::other("Unexpected USB completion")),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}
impl Drop for Queue<'_> {
    fn drop(&mut self) {
        for item in &mut self.pending {
            // SAFETY: DISCARD uses the address of a submitted URB; allocations remain owned until reap.
            let _ = unsafe { ioctl(&self.device.file, libc::_IO(USB, 11), &raw mut *item.urb) };
        }
        while !self.pending.is_empty() {
            if let Err(e) = self.reap(true) {
                // ENODEV after cancellation means usbfs disconnected and quiesced the interface.
                if e.raw_os_error() != Some(libc::ENODEV) {
                    // A broken completion queue cannot prove ownership returned. Preserve its buffers.
                    for mut item in self.pending.drain(..) {
                        item.reply.take();
                        std::mem::forget(item);
                    }
                }
                break;
            }
        }
    }
}

struct Connection {
    wake: Arc<WakePipe>,
    stop: Arc<AtomicBool>,
    output: u8,
    tx: mpsc::Sender<Transfer>,
    join: Mutex<Vec<JoinHandle<()>>>,
}
impl UsbConnection for Connection {
    fn max_packet_size(&self) -> usize {
        BUFFER
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        if self.stop.load(Ordering::Acquire) {
            return Err(Error::disconnected());
        }
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Transfer::new(
                self.output,
                bytes[..bytes.len().min(BUFFER)].to_vec(),
                Some(tx),
            ))
            .map_err(|_| Error::disconnected())?;
        self.wake.wake().map_err(pal)?;
        rx.recv().map_err(|_| Error::disconnected())?
    }
    fn close(&self) -> Result<()> {
        self.stop.store(true, Ordering::Release);
        self.wake.wake().map_err(pal)?;
        let handles = std::mem::take(&mut *self.join.lock().unwrap_or_else(|e| e.into_inner()));
        for j in handles {
            if j.thread().id() != thread::current().id() {
                j.join()
                    .map_err(|_| Error::new(ErrorCode::Internal, "USB worker panicked"))?;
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

#[cfg(test)]
#[path = "../../tests/unit/usbfs.rs"]
mod tests;
