use crate::driver::{io_error, pal_error, start_reader, Duplex};
use crate::{
    DataBits, InputLine, OutputLine, Parity, SerialConnection, SerialEndpoint, SerialFlowControl,
    StopBits,
};
use allblue_core::{
    Error, ErrorCode, InboundSink, Result, WriteCancellation, WriteCapabilities, WriteConfirmation,
};
use allblue_pal::unix::{poll_fd_interruptible, PollOutcome, WakePipe};
use rustix::termios::{self, ControlModes as C, InputModes as I, SpecialCodeIndex as V};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[cfg(target_os = "android")]
pub use super::android_tty::AndroidTtyBackend as UnixTermiosBackend;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use crate::SerialBackend;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use allblue_core::{ALLBlueDevice, DiscoveryBackend, DiscoverySink};

#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
pub struct UnixTermiosBackend;
struct Port {
    file: File,
    wake: WakePipe,
    modem: Mutex<()>,
    write_timeout: Option<std::time::Duration>,
}
fn errno(e: rustix::io::Errno) -> Error {
    io_error(e.into())
}

fn exclusive(result: rustix::io::Result<()>) -> Result<()> {
    use rustix::io::Errno;
    match result {
        Ok(()) | Err(Errno::NOTTY) => Ok(()),
        // Android SELinux may deny exclusive mode even on an already-open PTY.
        #[cfg(target_os = "android")]
        Err(Errno::ACCESS | Errno::PERM) => Ok(()),
        Err(e) => Err(errno(e)),
    }
}

#[cfg(test)]
#[test]
fn exclusive_mode_permission_policy() {
    use rustix::io::Errno;
    assert!(exclusive(Err(Errno::NOTTY)).is_ok());
    for e in [Errno::ACCESS, Errno::PERM] {
        assert_eq!(exclusive(Err(e)).is_ok(), cfg!(target_os = "android"));
    }
    assert!(exclusive(Err(Errno::BADF)).is_err());
}

#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
impl SerialBackend for UnixTermiosBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        crate::discovery::native_devices()
    }
    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        crate::discovery::native_scan(sink)
    }
    fn open_port(
        &self,
        endpoint: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialConnection>> {
        open_tty(endpoint, sink)
    }
}

pub(super) fn open_tty(
    endpoint: &SerialEndpoint,
    sink: Arc<dyn InboundSink>,
) -> Result<Arc<dyn SerialConnection>> {
    if endpoint.android_fd.is_some() {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "USB host descriptor requires a USB backend",
        ));
    }
    let wake = WakePipe::new().map_err(pal_error)?;
    let flags = libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC;
    // TIOCEXCL alone does not exclude a second open of a macOS PTY.
    #[cfg(target_os = "macos")]
    let flags = flags | libc::O_EXLOCK;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(flags)
        .open(&endpoint.path)
        .map_err(|e| {
            if cfg!(target_os = "macos") && e.kind() == io::ErrorKind::WouldBlock {
                Error::new(ErrorCode::Busy, "serial port is already open")
            } else {
                io_error(e)
            }
        })?;
    exclusive(termios::ioctl_tiocexcl(&file))?;
    let port = Port {
        file,
        wake,
        modem: Mutex::new(()),
        write_timeout: endpoint.channel.write_stall_timeout,
    };
    configure(&port.file, endpoint)?;
    start_reader(Arc::new(port), sink)
}
impl Drop for Port {
    fn drop(&mut self) {
        // A PTY master or another existing descriptor can keep the tty alive.
        let _ = termios::ioctl_tiocnxcl(&self.file);
    }
}
fn configure(file: &File, e: &SerialEndpoint) -> Result<()> {
    let mut t = termios::tcgetattr(file).map_err(errno)?;
    t.make_raw();
    t.local_modes.remove(termios::LocalModes::ECHOE);
    t.input_modes
        .remove(I::IXON | I::IXOFF | I::IXANY | I::INPCK | I::IGNPAR);
    t.control_modes
        .remove(C::CSIZE | C::PARENB | C::PARODD | C::CSTOPB | C::CRTSCTS);
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    t.control_modes.remove(C::CMSPAR);
    t.control_modes.insert(
        C::CLOCAL
            | C::CREAD
            | match e.data_bits {
                DataBits::Five => C::CS5,
                DataBits::Six => C::CS6,
                DataBits::Seven => C::CS7,
                DataBits::Eight => C::CS8,
            },
    );
    t.control_modes.set(C::PARENB, e.parity != Parity::None);
    t.control_modes.set(C::PARODD, e.parity == Parity::Odd);
    t.control_modes.set(C::CSTOPB, e.stop_bits == StopBits::Two);
    t.control_modes
        .set(C::CRTSCTS, e.flow_control == SerialFlowControl::RtsCts);
    t.input_modes.set(
        I::IXON | I::IXOFF,
        e.flow_control == SerialFlowControl::XonXoff,
    );
    t.special_codes[V::VSTART] = 0x11;
    t.special_codes[V::VSTOP] = 0x13;
    t.special_codes[V::VMIN] = 0;
    t.special_codes[V::VTIME] = 0;
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    let base_rate = e.baud_rate; // TCSETS2 uses BOTHER for nonstandard speeds.
    #[cfg(target_os = "macos")]
    let base_rate = match e.baud_rate {
        50 | 75 | 110 | 134 | 150 | 200 | 300 | 600 | 1200 | 1800 | 2400 | 4800 | 9600 | 19200
        | 38400 | 57600 | 115200 | 230400 => e.baud_rate,
        _ => 9600,
    };
    t.set_speed(base_rate).map_err(errno)?;
    termios::tcsetattr(file, termios::OptionalActions::Now, &t).map_err(errno)?;
    #[cfg(target_os = "macos")]
    if base_rate != e.baud_rate {
        let speed = libc::speed_t::from(e.baud_rate);
        const IOSSIOSPEED: libc::c_ulong =
            0x8000_0000 | ((core::mem::size_of::<libc::speed_t>() as libc::c_ulong) << 16) | 0x5402;
        #[cfg(target_pointer_width = "64")]
        const _: () = assert!(IOSSIOSPEED == 0x8008_5402);
        #[cfg(target_pointer_width = "32")]
        const _: () = assert!(IOSSIOSPEED == 0x8004_5402);
        // SAFETY: IOSSIOSPEED reads one speed_t; file and speed remain live for the call.
        if unsafe { libc::ioctl(file.as_raw_fd(), IOSSIOSPEED, &speed) } < 0 {
            return Err(io_error(io::Error::last_os_error()));
        }
    }
    Ok(())
}
impl Port {
    fn transfer(
        &self,
        event: i16,
        cancel: Option<&WriteCancellation>,
        mut op: impl FnMut() -> io::Result<usize>,
    ) -> Result<usize> {
        let deadline = self
            .write_timeout
            .filter(|_| event == libc::POLLOUT)
            .and_then(|d| std::time::Instant::now().checked_add(d));
        loop {
            let wait_until = if let Some(cancel) = cancel {
                cancel.check()?;
                let next_check = Instant::now() + Duration::from_millis(25);
                Some(deadline.map_or(next_check, |end| end.min(next_check)))
            } else {
                deadline
            };
            match poll_fd_interruptible(self.file.as_fd(), self.wake.read_fd(), event, wait_until)
                .map_err(pal_error)?
            {
                PollOutcome::Ready(flags) if flags & event != 0 => {
                    if let Some(cancel) = cancel {
                        cancel.check()?;
                    }
                    match op() {
                        Ok(n) => return Ok(n),
                        Err(e)
                            if matches!(
                                e.kind(),
                                io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                            ) =>
                        {
                            continue
                        }
                        Err(e) => return Err(io_error(e)),
                    }
                }
                PollOutcome::TimedOut if deadline.is_none_or(|end| Instant::now() < end) => {
                    continue
                }
                PollOutcome::TimedOut => return Err(Error::timeout()),
                _ => return Err(Error::disconnected()),
            }
        }
    }
    fn modem_bits(&self) -> Result<libc::c_int> {
        let mut bits = 0;
        // SAFETY: TIOCMGET writes a c_int to the initialized output on a live descriptor.
        if unsafe { libc::ioctl(self.file.as_raw_fd(), libc::TIOCMGET, &mut bits) } < 0 {
            return Err(io_error(io::Error::last_os_error()));
        }
        Ok(bits)
    }
}
impl Duplex for Port {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        self.transfer(libc::POLLIN, None, || (&self.file).read(bytes))
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        self.transfer(libc::POLLOUT, None, || (&self.file).write(bytes))
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        WriteCapabilities {
            confirmation: WriteConfirmation::OsAccepted,
            observes_submission: true,
            datagram: false,
        }
    }
    fn write_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        let n = self.transfer(libc::POLLOUT, Some(cancel), || (&self.file).write(bytes))?;
        if n == bytes.len() {
            submitted();
        }
        Ok(n)
    }
    fn cancel(&self) -> Result<()> {
        self.wake.wake().map_err(pal_error)
    }
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        let _guard = self.modem.lock().unwrap_or_else(PoisonError::into_inner);
        let mask = match line {
            OutputLine::Dtr => libc::TIOCM_DTR,
            OutputLine::Rts => libc::TIOCM_RTS,
        };
        let bits = self.modem_bits()?;
        let bits = if enabled { bits | mask } else { bits & !mask };
        // SAFETY: TIOCMSET reads one c_int from bits while the file remains open.
        if unsafe { libc::ioctl(self.file.as_raw_fd(), libc::TIOCMSET, &bits) } < 0 {
            return Err(io_error(io::Error::last_os_error()));
        }
        Ok(())
    }
    fn line(&self, line: InputLine) -> Result<bool> {
        let mask = match line {
            InputLine::Cts => libc::TIOCM_CTS,
            InputLine::Dsr => libc::TIOCM_DSR,
            InputLine::Dcd => libc::TIOCM_CAR,
            InputLine::Ri => libc::TIOCM_RNG,
        };
        Ok(self.modem_bits()? & mask != 0)
    }
    fn flush(&self) -> Result<()> {
        termios::tcdrain(&self.file).map_err(errno)
    }
    fn send_break(&self) -> Result<()> {
        termios::tcsendbreak(&self.file).map_err(errno)
    }
}
#[cfg(target_os = "macos")]
pub(crate) use apple::native_scan;

#[cfg(target_os = "macos")]
mod apple {
    use super::*;
    use crate::discovery::monitor;
    use core_foundation::{
        base::{CFOptionFlags, TCFType},
        filedescriptor::{kCFFileDescriptorReadCallBack, CFFileDescriptor, CFFileDescriptorRef},
        runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopSource},
    };
    use io_kit_sys::{self as kit, types::io_iterator_t};
    use std::{
        ffi::c_void,
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    struct Notifications {
        port: kit::IONotificationPortRef,
        iterators: Vec<io_iterator_t>,
    }
    impl Drop for Notifications {
        fn drop(&mut self) {
            // SAFETY: this worker owns the notification port and all registered iterators.
            unsafe {
                for iter in self.iterators.drain(..) {
                    kit::IOObjectRelease(iter);
                }
                kit::IONotificationPortDestroy(self.port);
            }
        }
    }
    unsafe extern "C" fn drain(_: *mut c_void, iterator: io_iterator_t) {
        loop {
            // SAFETY: the live matching iterator returns an owned object or zero.
            let entry = unsafe { kit::IOIteratorNext(iterator) };
            if entry == 0 {
                break;
            }
            // SAFETY: release exactly the reference returned by IOIteratorNext.
            unsafe { kit::IOObjectRelease(entry) };
        }
    }
    impl Notifications {
        fn new() -> Result<Self> {
            // SAFETY: zero selects the system default I/O master port.
            let port = unsafe { kit::IONotificationPortCreate(0) };
            if port.is_null() {
                return Err(Error::new(ErrorCode::Io, "Create serial notification port"));
            }
            let mut active = Self {
                port,
                iterators: Vec::new(),
            };
            for kind in [
                kit::keys::kIOFirstMatchNotification,
                kit::keys::kIOTerminatedNotification,
            ] {
                // SAFETY: the service class is a static NUL-terminated C string.
                let class = unsafe { kit::IOServiceMatching(c"IOSerialBSDClient".as_ptr()) };
                if class.is_null() {
                    return Err(Error::new(ErrorCode::Io, "Match serial service class"));
                }
                let mut iter = 0;
                // SAFETY: registration consumes class, initializes iter, and drain uses no context.
                let rc = unsafe {
                    kit::IOServiceAddMatchingNotification(
                        port,
                        kind.cast_mut(),
                        class,
                        drain,
                        std::ptr::null_mut(),
                        &mut iter,
                    )
                };
                if rc != 0 {
                    return Err(
                        Error::new(ErrorCode::Io, "Register serial notification").with_os_error(rc)
                    );
                }
                active.iterators.push(iter);
                // SAFETY: drain the owned iterator to arm delivery of subsequent changes.
                unsafe { drain(std::ptr::null_mut(), iter) };
            }
            Ok(active)
        }
    }
    extern "C" fn wake(_: CFFileDescriptorRef, _: CFOptionFlags, _: *mut c_void) {}

    pub(crate) fn native_scan(sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        let pipe = Arc::new(WakePipe::new().map_err(pal_error)?);
        let cancel = pipe.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        monitor::start(
            sink,
            move || {
                stop.store(true, Ordering::Release);
                let _ = cancel.wake();
            },
            move |sink, ready| {
                let notices = Notifications::new()?;
                // SAFETY: notices owns the port. The source returned follows the Get rule.
                let raw = unsafe { kit::IONotificationPortGetRunLoopSource(notices.port) };
                if raw.is_null() {
                    return Err(Error::new(ErrorCode::Io, "Get serial notification source"));
                }
                // SAFETY: raw is a live non-null run loop source retained by the wrapper.
                let source = unsafe { CFRunLoopSource::wrap_under_get_rule(raw) };
                let fd = CFFileDescriptor::new(pipe.read_fd().as_raw_fd(), false, wake, None)
                    .ok_or_else(|| {
                        Error::new(ErrorCode::Io, "Create scan cancellation descriptor")
                    })?;
                let interrupt = fd
                    .to_run_loop_source(0)
                    .ok_or_else(|| Error::new(ErrorCode::Io, "Create scan cancellation source"))?;
                let run_loop = CFRunLoop::get_current();
                // SAFETY: CoreFoundation provides the default mode as a process-lifetime constant.
                let mode = unsafe { kCFRunLoopDefaultMode };
                let mut snapshot = monitor::Snapshot::default();
                snapshot.refresh(sink)?;
                run_loop.add_source(&source, mode);
                run_loop.add_source(&interrupt, mode);
                fd.enable_callbacks(kCFFileDescriptorReadCallBack);
                ready();
                let result = loop {
                    if stopped.load(Ordering::Acquire) {
                        break Ok(());
                    }
                    CFRunLoop::run_in_mode(mode, Duration::from_secs(86400), true);
                    if !stopped.load(Ordering::Acquire) {
                        if let Err(e) = snapshot.refresh(sink) {
                            break Err(e);
                        }
                    }
                };
                run_loop.remove_source(&interrupt, mode);
                run_loop.remove_source(&source, mode);
                fd.invalidate();
                result
            },
        )
    }
}
