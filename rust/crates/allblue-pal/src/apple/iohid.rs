//! IOHID callbacks and report requests run on their owning run-loop thread.
use super::collections::{collections, describe, manager};
use super::run_loop::Signal;
use crate::hid::Collection;
use core_foundation::base::TCFType;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoopGetCurrent};
use io_kit_sys::hid::{base::IOHIDDeviceRef, device::*, keys::*, manager::*};
use io_kit_sys::ret::*;
use std::ffi::c_void;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

type Reply = mpsc::SyncSender<io::Result<Vec<u8>>>;
enum Command {
    Set(u32, u8, Vec<u8>, Reply),
    Get(u8, Vec<u8>, Reply),
    Stop,
}
fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "HID device disconnected")
}
fn check(result: IOReturn) -> io::Result<()> {
    if result == 0 {
        return Ok(());
    }
    let kind = if result == kIOReturnNoDevice {
        io::ErrorKind::NotConnected
    } else if [kIOReturnNotPermitted, kIOReturnNotPrivileged].contains(&result) {
        io::ErrorKind::PermissionDenied
    } else if result == kIOReturnExclusiveAccess {
        io::ErrorKind::ResourceBusy
    } else {
        io::ErrorKind::Other
    };
    Err(io::Error::new(kind, format!("IOHID returned {result:#x}")))
}

pub struct Session {
    tx: mpsc::Sender<Command>,
    wake: Arc<Signal>,
    worker: Option<JoinHandle<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        self.wake.wake();
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

type Ready = mpsc::SyncSender<io::Result<Arc<Signal>>>;
fn start(
    run: impl FnOnce(&Ready, mpsc::Receiver<Command>) -> io::Result<()> + Send + 'static,
) -> io::Result<Session> {
    let (ready, result) = mpsc::sync_channel(1);
    let (tx, rx) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("io.allblue.hid".into())
        .spawn(move || {
            if let Err(e) = run(&ready, rx) {
                let _ = ready.try_send(Err(e));
            }
        })?;
    let wake = result.recv().map_err(|_| disconnected())??;
    Ok(Session {
        tx,
        wake,
        worker: Some(worker),
    })
}

type Arrival = Box<dyn Fn(Collection) + Send>;
unsafe extern "C" fn matching(
    context: *mut c_void,
    result: IOReturn,
    _: *mut c_void,
    dev: IOHIDDeviceRef,
) {
    if result == 0 && !dev.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let Some(info) = describe(dev) {
                // SAFETY: the scheduling thread keeps the registered callback alive until unscheduled.
                (unsafe { &*context.cast::<Arrival>() })(info);
            }
        }));
    }
}
pub fn discover(callback: impl Fn(Collection) + Send + 'static) -> io::Result<Session> {
    start(move |ready, rx| {
        let manager = manager()?;
        let raw = manager.as_CFTypeRef().cast_mut().cast();
        let wake = Signal::new()?;
        let mut arrival: Arrival = Box::new(callback);
        // SAFETY: the manager and context remain live on this thread until unscheduled.
        unsafe {
            IOHIDManagerRegisterDeviceMatchingCallback(
                raw,
                matching,
                (&mut arrival as *mut Arrival).cast(),
            );
            IOHIDManagerScheduleWithRunLoop(raw, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
        }
        let _ = ready.send(Ok(wake.clone()));
        while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            wake.wait();
        }
        // SAFETY: detach on the same thread before dropping the callback and manager.
        unsafe {
            IOHIDManagerUnscheduleFromRunLoop(raw, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
        }
        Ok(())
    })
}

type Input = Box<dyn Fn(Option<(u8, &[u8])>) + Send>;
struct Context {
    sink: Input,
    capacity: usize,
}
unsafe extern "C" fn input(
    context: *mut c_void,
    result: IOReturn,
    _: *mut c_void,
    _: IOHIDReportType,
    report_id: u32,
    report: *mut u8,
    length: isize,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: this is the Context installed with the device's input buffer.
        let ctx = unsafe { &*context.cast::<Context>() };
        if result != 0 {
            (ctx.sink)(None);
            return;
        }
        let Ok(id) = u8::try_from(report_id) else {
            return;
        };
        let Ok(len) = usize::try_from(length) else {
            return;
        };
        if len > ctx.capacity || (len != 0 && report.is_null()) {
            return;
        }
        let bytes = if len == 0 {
            &[]
        } else {
            // SAFETY: IOHID supplied this non-null buffer and bounded initialized length.
            unsafe { std::slice::from_raw_parts(report, len) }
        };
        if id == 0 {
            (ctx.sink)(Some((0, bytes)));
        } else if bytes.first() == Some(&id) {
            (ctx.sink)(Some((id, &bytes[1..])));
        }
    }));
}
unsafe extern "C" fn removed(context: *mut c_void, _: IOReturn, _: *mut c_void) {
    // SAFETY: the scheduling thread retains the same Context through removal.
    let ctx = unsafe { &*context.cast::<Context>() };
    let _ = catch_unwind(AssertUnwindSafe(|| (ctx.sink)(None)));
}
fn command(dev: IOHIDDeviceRef, cmd: Command) -> bool {
    match cmd {
        Command::Set(kind, id, buf, reply) => {
            // SAFETY: dev is open on this thread; the immutable buffer lives through SetReport.
            let result = unsafe {
                IOHIDDeviceSetReport(dev, kind, id.into(), buf.as_ptr(), buf.len() as isize)
            };
            let _ = reply.send(check(result).map(|_| Vec::new()));
        }
        Command::Get(id, mut buf, reply) => {
            let mut size = buf.len() as isize;
            // SAFETY: dev is open; IOHID receives the buffer capacity and returns bytes written.
            let result = unsafe {
                IOHIDDeviceGetReport(
                    dev,
                    kIOHIDReportTypeFeature,
                    id.into(),
                    buf.as_mut_ptr(),
                    &mut size,
                )
            };
            let _ = reply.send(check(result).and_then(|_| {
                let n = usize::try_from(size)
                    .ok()
                    .filter(|n| *n <= buf.len())
                    .ok_or_else(|| io::Error::other("Invalid HID report length"))?;
                buf.truncate(n);
                Ok(buf)
            }));
        }
        Command::Stop => return false,
    }
    true
}

impl Session {
    pub fn open(
        path: String,
        sink: impl Fn(Option<(u8, &[u8])>) + Send + 'static,
    ) -> io::Result<Self> {
        start(move |ready, rx| {
            let (owned, info) = collections()?
                .into_iter()
                .find(|(_, info)| info.path == path)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HID device not found"))?;
            let dev = owned.as_CFTypeRef().cast_mut().cast();
            let mut buf = vec![0u8; info.lengths[0].clamp(1, 65536)];
            let mut ctx = Context {
                sink: Box::new(sink),
                capacity: buf.len(),
            };
            let wake = Signal::new()?;
            // SAFETY: the retained device, fixed-size buffer and context stay on this thread.
            unsafe {
                check(IOHIDDeviceOpen(dev, 0))?;
                let pointer = (&mut ctx as *mut Context).cast();
                IOHIDDeviceRegisterInputReportCallback(
                    dev,
                    buf.as_mut_ptr(),
                    buf.len() as isize,
                    input,
                    pointer,
                );
                IOHIDDeviceRegisterRemovalCallback(dev, removed, pointer);
                IOHIDDeviceScheduleWithRunLoop(dev, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
            }
            let _ = ready.send(Ok(wake.clone()));
            loop {
                match rx.try_recv() {
                    Ok(cmd) => {
                        if !command(dev, cmd) {
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => wake.wait(),
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            }
            // SAFETY: unschedule and close on the owner thread before releasing buffer and context.
            unsafe {
                IOHIDDeviceUnscheduleFromRunLoop(dev, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
                IOHIDDeviceClose(dev, 0);
            }
            Ok(())
        })
    }

    fn call(&self, build: impl FnOnce(Reply) -> Command) -> io::Result<Vec<u8>> {
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.thread().id() == thread::current().id())
        {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Recursive IOHID report request",
            ));
        }
        let (reply, result) = mpsc::sync_channel(1);
        self.tx.send(build(reply)).map_err(|_| disconnected())?;
        self.wake.wake();
        result.recv().map_err(|_| disconnected())?
    }
    pub fn set_report(&self, feature: bool, id: u8, raw: Vec<u8>) -> io::Result<()> {
        let kind = if feature {
            kIOHIDReportTypeFeature
        } else {
            kIOHIDReportTypeOutput
        };
        self.call(|reply| Command::Set(kind, id, raw, reply))
            .map(|_| ())
    }
    pub fn get_feature(&self, id: u8, buffer: Vec<u8>) -> io::Result<Vec<u8>> {
        self.call(|reply| Command::Get(id, buffer, reply))
    }
}
