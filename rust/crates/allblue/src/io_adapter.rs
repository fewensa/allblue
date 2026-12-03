use crate::{Channel, Error, ErrorCode, Result, WriteMode};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

pub(crate) fn io_error(err: Error) -> io::Error {
    let kind = match err.code() {
        ErrorCode::Timeout => io::ErrorKind::TimedOut,
        ErrorCode::Disconnected => io::ErrorKind::BrokenPipe,
        ErrorCode::Permission => io::ErrorKind::PermissionDenied,
        ErrorCode::InvalidArg | ErrorCode::PacketTooBig => io::ErrorKind::InvalidInput,
        ErrorCode::NotFound => io::ErrorKind::NotFound,
        ErrorCode::Unsupported => io::ErrorKind::Unsupported,
        ErrorCode::Busy => io::ErrorKind::ResourceBusy,
        ErrorCode::Cancelled => io::ErrorKind::Interrupted,
        ErrorCode::Io | ErrorCode::Internal => io::ErrorKind::Other,
    };
    io::Error::new(kind, err)
}

pub(crate) fn read_result(result: Result<usize>) -> io::Result<usize> {
    match result {
        Err(err) if err.code() == ErrorCode::Disconnected => Ok(0),
        result => result.map_err(io_error),
    }
}

pub struct StdIoBuilder {
    channel: Channel,
    read_timeout: Option<Duration>,
    write_mode: WriteMode,
}
impl StdIoBuilder {
    pub(crate) fn new(channel: Channel) -> Self {
        Self {
            channel,
            read_timeout: None,
            write_mode: WriteMode::Default,
        }
    }
    pub fn read_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.read_timeout = timeout;
        self
    }
    pub fn write_mode(mut self, mode: WriteMode) -> Self {
        self.write_mode = mode;
        self
    }
    pub fn build(self) -> StdIoChannel {
        StdIoChannel(self)
    }
}

/// Unbuffered standard I/O on the channel's pull-read track.
pub struct StdIoChannel(StdIoBuilder);
impl Read for StdIoChannel {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        read_result(self.0.channel.read(buf, self.0.read_timeout))
    }
}
impl Write for StdIoChannel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .channel
            .write(buf, self.0.write_mode)
            .map_err(io_error)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
