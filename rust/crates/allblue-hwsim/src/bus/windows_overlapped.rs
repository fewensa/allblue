//! A channel backed by the same overlapped stream used by native Windows transports.
use allblue_core::{
    Channel, ChannelConfig, ConnectionState, Error, ErrorCode, RawDriver, Result, Transport,
};
use allblue_pal::{
    windows::{CancelToken, DuplexNamedPipePair, OverlappedNamedPipeServer, Win32OverlappedStream},
    PalError,
};
use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_NOT_CONNECTED,
    ERROR_TIMEOUT,
};

fn io_error(error: PalError) -> Error {
    let code = match error.os_code.map(|n| n as u32) {
        Some(
            ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED | ERROR_OPERATION_ABORTED,
        ) => ErrorCode::Disconnected,
        Some(ERROR_TIMEOUT) => ErrorCode::Timeout,
        _ => ErrorCode::Io,
    };
    let result = Error::new(code, error.context);
    match error.os_code {
        Some(n) => result.with_os_error(n),
        None => result,
    }
}

struct PipeDriver {
    client: Arc<Win32OverlappedStream>,
    cancel: Arc<CancelToken>,
    reader: Mutex<Option<JoinHandle<()>>>,
    write_timeout: Option<Duration>,
}

impl RawDriver for PipeDriver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        32 * 1024
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, data: &[u8]) -> Result<usize> {
        self.client
            .write(data, &self.cancel, self.write_timeout)
            .map_err(io_error)
    }
    fn close(&self) -> Result<()> {
        self.cancel.cancel().map_err(io_error)?;
        let reader = self
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(reader) = reader {
            if reader.thread().id() != thread::current().id() {
                reader
                    .join()
                    .map_err(|_| Error::new(ErrorCode::Internal, "pipe reader panicked"))?;
            }
        }
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn open_channel(config: ChannelConfig) -> Result<(Channel, OverlappedNamedPipeServer)> {
    let pair = DuplexNamedPipePair::open().map_err(io_error)?;
    let write_timeout = config.write_stall_timeout;
    let channel = Channel::open_with(config, |sink| {
        let client = Arc::new(pair.client);
        let cancel = Arc::new(CancelToken::new().map_err(io_error)?);
        let input = client.clone();
        let stop = cancel.clone();
        let reader = thread::Builder::new()
            .name("vhil-pipe-reader".into())
            .spawn(move || {
                let mut buffer = [0; 32 * 1024];
                loop {
                    match input.read(&mut buffer, &stop, None) {
                        Ok(0) => break,
                        Ok(n) => sink.push_data(&buffer[..n]),
                        Err(e) => {
                            sink.report_error(io_error(e));
                            break;
                        }
                    }
                }
                sink.notify_state_changed(ConnectionState::Disconnected);
            })
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Box::new(PipeDriver {
            client,
            cancel,
            reader: Mutex::new(Some(reader)),
            write_timeout,
        }))
    })?;
    Ok((channel, pair.server))
}
