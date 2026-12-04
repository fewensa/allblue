use crate::discovery::{monitor, native_devices};
use crate::driver::{io_error, pal_error, start_reader, Duplex};
use crate::{
    InputLine, OutputLine, Parity, SerialBackend, SerialConnection, SerialEndpoint,
    SerialFlowControl, StopBits,
};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
    WriteCancellation, WriteCapabilities, WriteConfirmation,
};
use allblue_pal::windows::{CancelToken, OwnedHandle, Win32OverlappedStream};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::{
    fs::OpenOptionsExt,
    io::{AsRawHandle, IntoRawHandle},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, SyncSender},
    Arc,
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::{Communication::*, DeviceAndDriverInstallation::*},
        Foundation::ERROR_OPERATION_ABORTED,
        Storage::FileSystem::FILE_FLAG_OVERLAPPED,
    },
};

pub struct WindowsComBackend;
struct Port {
    control: File,
    stream: Win32OverlappedStream,
    cancel: CancelToken,
    closed: AtomicBool,
    write_timeout: std::time::Duration,
}

fn port_path(path: &str) -> Result<String> {
    if path.starts_with(r"\\.\") || path.starts_with(r"\\?\") {
        return Ok(path.to_owned());
    }
    let path = path.to_ascii_uppercase();
    let number = path
        .strip_prefix("COM")
        .filter(|n| !n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if number.is_none() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Expected a COM port name",
        ));
    }
    Ok(format!(r"\\.\{path}"))
}

fn checked(ok: i32) -> Result<()> {
    if ok == 0 {
        Err(io_error(io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

impl SerialBackend for WindowsComBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        native_devices()
    }
    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        start_scan(sink)
    }
    fn open_port(
        &self,
        e: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialConnection>> {
        if e.android_fd.is_some() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "USB host descriptor requires a USB backend",
            ));
        }
        let control = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(port_path(&e.path)?)
            .map_err(io_error)?;
        configure(&control, e)?;
        let raw = control.try_clone().map_err(io_error)?.into_raw_handle();
        // SAFETY: the duplicate is solely owned and requires CloseHandle.
        let handle = unsafe { OwnedHandle::from_raw(raw) }.map_err(pal_error)?;
        // SAFETY: this duplicates the overlapped file above with default completion notifications.
        let stream = unsafe { Win32OverlappedStream::new(handle) };
        start_reader(
            Arc::new(Port {
                control,
                stream,
                cancel: CancelToken::new().map_err(pal_error)?,
                closed: AtomicBool::new(false),
                write_timeout: e
                    .channel
                    .write_stall_timeout
                    .unwrap_or(std::time::Duration::from_secs(30)),
            }),
            sink,
        )
    }
}

fn configure(file: &File, e: &SerialEndpoint) -> Result<()> {
    let h = file.as_raw_handle();
    // SAFETY: DCB is a plain C record; initialize length before GetCommState fills it.
    let mut dcb: DCB = unsafe { std::mem::zeroed() };
    dcb.DCBlength = size_of::<DCB>() as u32;
    // SAFETY: file is live and dcb is valid writable storage.
    checked(unsafe { GetCommState(h, &mut dcb) })?;
    dcb.BaudRate = e.baud_rate;
    dcb.ByteSize = e.data_bits as u8;
    dcb.Parity = match e.parity {
        Parity::None => NOPARITY,
        Parity::Odd => ODDPARITY,
        Parity::Even => EVENPARITY,
    };
    dcb.StopBits = match e.stop_bits {
        StopBits::One => ONESTOPBIT,
        StopBits::Two => TWOSTOPBITS,
    };
    // DCB bit fields: binary, parity checking, CTS gating, DTR enabled,
    // transmit/receive XON/XOFF, and RTS enabled (1) or handshaking (2).
    let handshake = e.flow_control == SerialFlowControl::RtsCts;
    let software = e.flow_control == SerialFlowControl::XonXoff;
    dcb._bitfield = 1
        | (u32::from(e.parity != Parity::None) << 1)
        | (u32::from(handshake) << 2)
        | (1 << 4)
        | (u32::from(software) << 8)
        | (u32::from(software) << 9)
        | ((1 + u32::from(handshake)) << 12);
    dcb.XonChar = 0x11;
    dcb.XoffChar = 0x13;
    let timeouts = COMMTIMEOUTS {
        ReadIntervalTimeout: u32::MAX,
        ReadTotalTimeoutMultiplier: u32::MAX,
        ReadTotalTimeoutConstant: 50,
        WriteTotalTimeoutMultiplier: 0,
        WriteTotalTimeoutConstant: 0,
    };
    // SAFETY: these synchronous configuration calls use a live COM handle and initialized records.
    unsafe {
        checked(SetCommState(h, &dcb))?;
        checked(SetupComm(h, 65536, 65536))?;
        checked(SetCommTimeouts(h, &timeouts))
    }
}
impl Port {
    fn escape(&self, command: u32) -> Result<()> {
        // SAFETY: command is a documented comm function and control owns the port.
        checked(unsafe { EscapeCommFunction(self.control.as_raw_handle(), command) })
    }
}
impl Duplex for Port {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        while !self.closed.load(Ordering::Acquire) {
            let n = self
                .stream
                .read(bytes, &self.cancel, None)
                .map_err(pal_error)?;
            if n != 0 {
                return Ok(n);
            } // Idle COMMTIMEOUTS completion.
        }
        Err(Error::disconnected())
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::disconnected());
        }
        self.stream
            .write(bytes, &self.cancel, Some(self.write_timeout))
            .map_err(pal_error)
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
        mut submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::disconnected());
        }
        cancel.check()?;
        self.stream
            .write_tracked_with_cancel(
                bytes,
                &self.cancel,
                Some(self.write_timeout),
                &|| cancel.check().is_err(),
                &mut submitted,
            )
            .map_err(|error| {
                let aborted = ERROR_OPERATION_ABORTED as i32;
                if error.os_code == Some(aborted) {
                    if self.closed.load(Ordering::Acquire) {
                        return Error::disconnected().with_os_error(aborted);
                    }
                    if let Err(cancelled) = cancel.check() {
                        return cancelled.with_os_error(aborted);
                    }
                }
                pal_error(error)
            })
    }
    fn cancel(&self) -> Result<()> {
        self.closed.store(true, Ordering::Release);
        self.cancel.cancel().map_err(pal_error)
    }
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        self.escape(match (line, enabled) {
            (OutputLine::Dtr, true) => SETDTR,
            (OutputLine::Dtr, false) => CLRDTR,
            (OutputLine::Rts, true) => SETRTS,
            (OutputLine::Rts, false) => CLRRTS,
        })
    }
    fn line(&self, line: InputLine) -> Result<bool> {
        let mut bits = 0u32;
        // SAFETY: the status output is writable and control stays live.
        checked(unsafe { GetCommModemStatus(self.control.as_raw_handle(), &mut bits) })?;
        let mask = match line {
            InputLine::Cts => 0x10,
            InputLine::Dsr => 0x20,
            InputLine::Ri => 0x40,
            InputLine::Dcd => 0x80,
        };
        Ok(bits & mask != 0)
    }
    fn flush(&self) -> Result<()> {
        // SAFETY: the live exclusive COM handle grants write access.
        checked(unsafe {
            windows_sys::Win32::Storage::FileSystem::FlushFileBuffers(self.control.as_raw_handle())
        })
    }
    fn send_break(&self) -> Result<()> {
        self.escape(SETBREAK)?;
        std::thread::sleep(std::time::Duration::from_millis(250));
        self.escape(CLRBREAK)
    }
}

// Callbacks only signal the discovery worker. Enumeration and user predicates
// run outside the configuration manager's notification lock.
struct Registration {
    handle: HCMNOTIFICATION,
    sender: Box<SyncSender<()>>,
}
impl Registration {
    fn new(guid: GUID, sender: SyncSender<()>) -> Result<Self> {
        let sender = Box::new(sender);
        // SAFETY: CM_NOTIFY_FILTER requires zeroed reserved fields and union padding.
        let mut filter: CM_NOTIFY_FILTER = unsafe { std::mem::zeroed() };
        filter.cbSize = size_of::<CM_NOTIFY_FILTER>() as u32;
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        filter.u.DeviceInterface.ClassGuid = guid;
        let mut handle = std::ptr::null_mut();
        // SAFETY: the boxed context has a stable address until unregister drains callbacks.
        let rc = unsafe {
            CM_Register_Notification(
                &filter,
                (&*sender as *const SyncSender<()>).cast(),
                Some(change),
                &mut handle,
            )
        };
        if rc != CR_SUCCESS {
            return Err(
                Error::new(ErrorCode::Io, "Register COM arrival notification")
                    .with_os_error(rc as i32),
            );
        }
        Ok(Self { handle, sender })
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: the registration is live and this runs outside its callback.
        let rc = unsafe { CM_Unregister_Notification(self.handle) };
        if rc != CR_SUCCESS {
            // The OS may still call into this context if unregister fails.
            let (empty, _) = mpsc::sync_channel(0);
            let _ = Box::leak(std::mem::replace(&mut self.sender, Box::new(empty)));
        }
    }
}
unsafe extern "system" fn change(
    _: HCMNOTIFICATION,
    context: *const std::ffi::c_void,
    _: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    // SAFETY: Registration retains this SyncSender through the last callback.
    let sender = unsafe { &*context.cast::<SyncSender<()>>() };
    let _ = sender.try_send(());
    0
}

fn start_scan(sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
    let (signal, events) = mpsc::sync_channel(1);
    let cancel = signal.clone();
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = stopped.clone();
    monitor::start(
        sink,
        move || {
            stop.store(true, Ordering::Release);
            let _ = cancel.try_send(());
        },
        move |sink, ready| {
            let _ports = Registration::new(
                GUID::from_u128(0x86e0d1e0_8089_11d0_9ce4_08003e301f73),
                signal.clone(),
            )?;
            let _modems = Registration::new(
                GUID::from_u128(0x2c7089aa_2e0e_11d1_b114_00c04fc2aae4),
                signal,
            )?;
            let mut snapshot = monitor::Snapshot::default();
            snapshot.refresh(sink)?;
            ready();
            while events.recv().is_ok() && !stopped.load(Ordering::Acquire) {
                snapshot.refresh(sink)?;
            }
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn com_names() -> Result<()> {
        for n in 1..=256 {
            assert_eq!(port_path(&format!("com{n}"))?, format!(r"\\.\COM{n}"));
        }
        for path in [r"\\.\COM17", r"\\?\COM8"] {
            assert_eq!(port_path(path)?, path);
        }
        assert!(port_path("COM0").is_err());
        Ok(())
    }
}
