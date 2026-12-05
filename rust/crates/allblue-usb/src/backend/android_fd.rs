//! USB Host descriptors share their usbfs completion queue with every duplicate.
//! The supplying host must reserve that queue for this connection until close.
use crate::{driver::reply, UsbConnection, UsbEndpoint};
use allblue_core::{Error, ErrorCode, InboundSink, Result};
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

mod descriptors;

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
/// Own a duplicate before transferring endpoint work to another thread.
pub fn duplicate_descriptor(raw: i32) -> Result<File> {
    // SAFETY: fcntl checks the supplied integer in the kernel; no Rust borrow is fabricated.
    let duplicate = unsafe { libc::fcntl(raw, libc::F_DUPFD_CLOEXEC, 0) };
    if duplicate < 0 {
        return Err(io_error(io::Error::last_os_error()));
    }
    // SAFETY: successful F_DUPFD_CLOEXEC returned a newly owned descriptor.
    Ok(unsafe { File::from_raw_fd(duplicate) })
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
    detach_kernel_driver: bool,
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
        Self::open_file(duplicate_descriptor(raw)?, endpoint, &accept)
    }

    pub(super) fn open_file(
        file: File,
        endpoint: &UsbEndpoint,
        accept: &dyn Fn(u16, u16, &crate::backend::UsbInterface) -> bool,
    ) -> Result<Self> {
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
        if head[17] > 1 || endpoint.configuration_value.is_some() {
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
            if endpoint
                .configuration_value
                .map_or(head[17] == 1 || prefix[5] == config[0], |wanted| {
                    wanted == prefix[5]
                })
            {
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
                    detach_kernel_driver: endpoint.detach_kernel_driver.unwrap_or(true),
                    claims: Vec::new(),
                };
                let ep = device.layout.endpoints;
                if endpoint.configuration_value.is_some() && prefix[5] != config[0] {
                    let mut value = u32::from(prefix[5]);
                    // SAFETY: USBDEVFS_SETCONFIGURATION reads one configuration number.
                    unsafe { ioctl(&device.file, libc::_IOR::<u32>(USB, 5), &mut value) }
                        .map_err(io_error)?;
                }
                device.claim(ep.interface)?;
                if ep.alternate != 0 || endpoint.alternate_setting.is_some() {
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
        let attached = !self.detach_kernel_driver
            || unsafe { ioctl(&self.file, DISCONNECT_CLAIM, &mut claim) }.is_err();
        if attached {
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
        receive: impl FnMut(&[u8]) + Send + 'static,
    ) -> Result<(Arc<dyn UsbConnection>, Arc<Self>)> {
        self.start_reader(sink, Box::new(receive))
    }

    fn start_reader(
        self,
        sink: Arc<dyn InboundSink>,
        mut receive: PacketHandler,
    ) -> Result<(Arc<dyn UsbConnection>, Arc<Self>)> {
        let device = Arc::new(self);
        let output = device.layout.endpoints.output;
        let wake = Arc::new(WakePipe::new().map_err(pal)?);
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Transfer>();
        let (incoming, delivery) = mpsc::channel::<Completion>();
        let (ready, started) = reply::channel();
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
                    if matches!(e.os_error(), Some(libc::ENODEV | libc::ESHUTDOWN)) {
                        crate::driver::device_removed(sink.as_ref(), e);
                    } else {
                        sink.report_terminal_error(e);
                    }
                }
            })
            .map_err(io_error)?;
        let (signal, closing, owner) = (wake.clone(), stop.clone(), device.clone());
        let worker = thread::Builder::new()
            .name("usb-fd".into())
            .spawn(move || {
                let mut ready = Some(ready);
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
                    if let Some(ready) = ready.take() {
                        ready.send(Ok(()));
                    }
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
                                return Err(if flags & libc::POLLHUP != 0 {
                                    io_error(io::Error::from_raw_os_error(libc::ENODEV))
                                } else {
                                    Error::disconnected()
                                });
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
                    report_worker_error(e, ready, &incoming);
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
        receive_reply(started)?;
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

fn receive_reply<T>(reply: reply::Receiver<Result<T>>) -> Result<T> {
    reply.recv().map_err(|_| Error::disconnected())?
}

fn report_worker_error(
    error: Error,
    ready: Option<reply::Sender<Result<()>>>,
    incoming: &mpsc::Sender<Completion>,
) {
    if let Some(ready) = ready {
        ready.send(Err(error.clone()));
    }
    let _ = incoming.send(Err(error));
}

type Reply = reply::Sender<Result<usize>>;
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
            reply.send(result.clone());
            result?;
        } else {
            incoming
                .send(Ok((self, result?)))
                .map_err(|_| Error::disconnected())?;
        }
        Ok(())
    }
}
type PacketHandler = Box<dyn FnMut(&[u8]) + Send>;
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
        let (tx, rx) = reply::channel();
        self.tx
            .send(Transfer::new(
                self.output,
                bytes[..bytes.len().min(BUFFER)].to_vec(),
                Some(tx),
            ))
            .map_err(|_| Error::disconnected())?;
        self.wake.wake().map_err(pal)?;
        receive_reply(rx)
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
