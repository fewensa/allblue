//! Channel and discovery adapters for the independent HarmonyOS PAL.
use crate::{Error, ErrorCode, Result};
use allblue_pal::ohos as pal;
pub use allblue_pal::ohos::{
    device_text, host, number, Handle, Op, Request, Value, CAP_NATIVE_SERIAL, CAP_USB,
    COMMAND_TIMEOUT, IO_POLL,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

impl From<pal::Error> for Error {
    fn from(error: pal::Error) -> Self {
        Self::new(error.code().into(), error.to_string())
    }
}

impl From<pal::ErrorCode> for ErrorCode {
    fn from(code: pal::ErrorCode) -> Self {
        use pal::ErrorCode as Pal;
        match code {
            Pal::InvalidArg => Self::InvalidArg,
            Pal::NotFound => Self::NotFound,
            Pal::Permission => Self::Permission,
            Pal::Timeout => Self::Timeout,
            Pal::Disconnected => Self::Disconnected,
            Pal::PacketTooBig => Self::PacketTooBig,
            Pal::Unsupported => Self::Unsupported,
            Pal::Busy => Self::Busy,
            Pal::Io => Self::Io,
            Pal::Internal => Self::Internal,
            Pal::Cancelled => Self::Cancelled,
        }
    }
}

impl PartialEq<ErrorCode> for pal::ErrorCode {
    fn eq(&self, code: &ErrorCode) -> bool {
        ErrorCode::from(*self) == *code
    }
}

pub fn invalid_reply(message: impl std::fmt::Display) -> Error {
    pal::invalid_reply(message).into()
}

pub fn records(value: &Value) -> Result<&[Value]> {
    Ok(pal::records(value)?)
}

pub fn identifier(value: &Value) -> Result<&str> {
    Ok(pal::identifier(value)?)
}

pub fn access(
    transport: u32,
    operation: crate::AccessOperation,
    target: &str,
    interactive: bool,
    timeout: Duration,
) -> Result<crate::AccessStatus> {
    use crate::AccessStatus::*;
    let reply = host().and_then(|host| {
        host.call(
            Op::Access,
            Request {
                timeout,
                flags: u32::from(interactive),
                arg0: transport,
                arg1: operation as u32,
                text: target,
                ..Request::default()
            },
        )
    });
    Ok(match reply {
        Ok(reply) => match reply.value {
            0 => Ready,
            1 => PermissionNeeded,
            2 => SelectionNeeded,
            3 => PairingNeeded,
            4 => PoweredOff,
            5 => Denied,
            6 => Unsupported,
            7 => RequiresOperation,
            8 => Unknown,
            9 => Cancelled,
            10 => Timeout,
            11 => MissingConfiguration,
            12 => Unavailable,
            _ => return Err(invalid_reply("invalid access state")),
        },
        Err(error) => return crate::AccessStatus::from_host_error(error.into(), interactive),
    })
}

pub fn scan(
    handle: Handle,
    device: impl Fn(Value) -> Result<()> + Send + 'static,
    error: impl Fn(Error) + Send + 'static,
    complete: impl FnOnce() + Send + 'static,
) -> Result<Box<dyn crate::DiscoveryBackend>> {
    use std::sync::Arc;
    let handle = Arc::new(handle);
    let active = handle.clone();
    crate::spawn_worker(
        Some("ohos-scan"),
        Box::new(move || {
            while active.is_live() {
                match active.call(
                    Op::ScanNext,
                    Request {
                        timeout: IO_POLL,
                        ..Request::default()
                    },
                ) {
                    Ok(reply) if active.is_live() && reply.value == 0 => {
                        if let Err(e) = reply.json().map_err(Error::from).and_then(&device) {
                            error(e);
                        }
                    }
                    Ok(reply) if active.is_live() && reply.value == 2 => {
                        complete();
                        break;
                    }
                    Ok(_) => {}
                    Err(e) if e.code() == ErrorCode::Timeout => {}
                    Err(e) => {
                        if active.is_live() {
                            error(e.into());
                        }
                        break;
                    }
                }
            }
            let _ = active.close();
        }),
    )
    .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    Ok(Box::new(Scan(handle)))
}

struct Scan(std::sync::Arc<Handle>);

impl crate::DiscoveryBackend for Scan {
    fn stop(&self) {
        let _ = self.0.close();
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

/// Poll device presence when the host enumeration API has no portable change events.
pub fn watch_devices(
    list: impl Fn() -> Result<Vec<crate::ALLBlueDevice>> + Send + 'static,
    sink: std::sync::Arc<dyn crate::DiscoverySink>,
) -> Result<Box<dyn crate::DiscoveryBackend>> {
    use std::sync::Arc;
    let initial = list()?;
    let stopped = Arc::new(AtomicBool::new(false));
    let active = stopped.clone();
    let worker = crate::spawn_worker(
        Some("ohos-device-watch"),
        Box::new(move || {
            let mut previous = Vec::new();
            let mut next = initial;
            loop {
                for device in &next {
                    if active.load(Ordering::Acquire) {
                        return;
                    }
                    if !previous.contains(device) {
                        sink.push_device(device.clone());
                    }
                }
                previous = next;
                std::thread::park_timeout(Duration::from_secs(1));
                if active.load(Ordering::Acquire) {
                    return;
                }
                match list() {
                    Ok(devices) => next = devices,
                    Err(error) => {
                        sink.report_error(error);
                        return;
                    }
                }
            }
        }),
    )
    .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    Ok(Box::new(DeviceWatch {
        stopped,
        worker: worker.thread().clone(),
    }))
}

struct DeviceWatch {
    stopped: std::sync::Arc<AtomicBool>,
    worker: std::thread::Thread,
}

impl crate::DiscoveryBackend for DeviceWatch {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.worker.unpark();
    }
}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        use crate::DiscoveryBackend;
        self.stop();
    }
}
