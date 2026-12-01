use super::{
    wait_overlapped_or_cancel, CancelToken, OverlappedEvent, OwnedHandle, Win32OverlappedStream,
};
use crate::PalError;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        },
        IO::OVERLAPPED,
    },
};

pub struct DuplexNamedPipePair {
    pub client: Win32OverlappedStream,
    pub server: OverlappedNamedPipeServer,
}

impl DuplexNamedPipePair {
    pub fn open() -> Result<Self, PalError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            r"\\.\pipe\allblue-vhil-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: wide is NUL-terminated and lives through the call; null selects default security.
        let raw = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                0,
                std::ptr::null(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            return Err(PalError::from_io(
                "create duplex pipe",
                io::Error::last_os_error(),
            ));
        }
        // SAFETY: the successful call transferred a unique CloseHandle-compatible handle.
        let handle = unsafe { OwnedHandle::from_raw(raw) }?;
        // SAFETY: this duplex handle has FILE_FLAG_OVERLAPPED and default completion notifications.
        let server = OverlappedNamedPipeServer(unsafe { Win32OverlappedStream::new(handle) });
        let client = Win32OverlappedStream::open(name, true, true)?;
        server.connect()?;
        Ok(Self { client, server })
    }
}

pub struct OverlappedNamedPipeServer(Win32OverlappedStream);

impl OverlappedNamedPipeServer {
    pub fn stream(&self) -> &Win32OverlappedStream {
        &self.0
    }

    fn connect(&self) -> Result<(), PalError> {
        let handle = self.0.as_handle();
        let event = OverlappedEvent::new()?;
        let cancel = CancelToken::new()?;
        // SAFETY: OVERLAPPED is a C record whose reserved fields must start at zero.
        let mut op: OVERLAPPED = unsafe { std::mem::zeroed() };
        op.hEvent = event.as_handle().as_raw_handle();
        // SAFETY: handle is the server end. The operation and event remain live until completion.
        if unsafe { ConnectNamedPipe(handle.as_raw_handle(), &mut op) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|n| n as u32) {
            Some(ERROR_PIPE_CONNECTED) => Ok(()), // The client opened before ConnectNamedPipe.
            Some(ERROR_IO_PENDING) => {
                // SAFETY: op has just been submitted on handle with its private event at this address.
                unsafe { wait_overlapped_or_cancel(handle, &mut op, &event, &cancel, None) }?;
                Ok(())
            }
            _ => Err(PalError::from_io("connect duplex pipe", error)),
        }
    }

    /// Wait until the client has consumed every buffered server write.
    pub fn flush(&self) -> Result<(), PalError> {
        // SAFETY: self retains the writable server handle throughout the call.
        if unsafe { FlushFileBuffers(self.0.as_handle().as_raw_handle()) } == 0 {
            return Err(PalError::from_io(
                "flush duplex pipe",
                io::Error::last_os_error(),
            ));
        }
        Ok(())
    }

    /// Break the connection immediately, discarding any unread data.
    pub fn disconnect_pipe(&self) -> Result<(), PalError> {
        // SAFETY: self owns the server handle. Disconnect does not close it or free pending I/O buffers.
        if unsafe { DisconnectNamedPipe(self.0.as_handle().as_raw_handle()) } == 0 {
            return Err(PalError::from_io(
                "disconnect duplex pipe",
                io::Error::last_os_error(),
            ));
        }
        Ok(())
    }
}
