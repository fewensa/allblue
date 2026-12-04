use std::{fmt, sync::Arc};

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    InvalidArg = -1,
    NotFound = -2,
    Permission = -3,
    Timeout = -4,
    Disconnected = -5,
    PacketTooBig = -6,
    Unsupported = -7,
    Busy = -8,
    Io = -9,
    Internal = -10,
    Cancelled = -11,
}

#[derive(Debug, Clone)]
pub struct Error {
    // Keep Result small across driver and ABI calls on the success path.
    detail: Arc<ErrorDetail>,
}

#[derive(Debug, Clone)]
struct ErrorDetail {
    code: ErrorCode,
    message: Box<str>,
    os_error: Option<i32>,
    bytes_written: usize,
    delivery_unknown: bool,
    transient_open: bool,
}

impl Error {
    // Keep diagnostic allocation out of each transport's success path.
    #[cold]
    #[inline(never)]
    pub fn new(code: ErrorCode, message: impl Into<Box<str>>) -> Self {
        Self {
            detail: Arc::new(ErrorDetail {
                code,
                message: message.into(),
                os_error: None,
                bytes_written: 0,
                delivery_unknown: false,
                transient_open: false,
            }),
        }
    }

    pub fn with_os_error(mut self, os_error: i32) -> Self {
        Arc::make_mut(&mut self.detail).os_error = Some(os_error);
        self
    }

    /// Confirmed prefix of the payload accepted before this write failed.
    pub fn bytes_written(&self) -> usize {
        self.detail.bytes_written
    }

    pub fn with_bytes_written(mut self, count: usize) -> Self {
        Arc::make_mut(&mut self.detail).bytes_written = count;
        self
    }

    /// Whether a submitted write packet may have reached the device even though
    /// it is outside the confirmed prefix returned by `bytes_written`.
    pub fn delivery_unknown(&self) -> bool {
        self.detail.delivery_unknown
    }

    pub fn with_delivery_unknown(mut self) -> Self {
        Arc::make_mut(&mut self.detail).delivery_unknown = true;
        self
    }

    /// Classify a failure after the backend has released partial open resources.
    pub fn with_transient_open(mut self) -> Self {
        if matches!(
            self.code(),
            ErrorCode::Io | ErrorCode::Busy | ErrorCode::Timeout
        ) {
            Arc::make_mut(&mut self.detail).transient_open = true;
        }
        self
    }

    pub fn is_transient_open(&self) -> bool {
        self.detail.transient_open
    }

    pub fn code(&self) -> ErrorCode {
        self.detail.code
    }
    pub fn message(&self) -> &str {
        &self.detail.message
    }
    pub fn os_error(&self) -> Option<i32> {
        self.detail.os_error
    }

    pub fn disconnected() -> Self {
        Self::new(ErrorCode::Disconnected, "Device disconnected")
    }

    pub fn cancelled(message: impl Into<Box<str>>) -> Self {
        Self::new(ErrorCode::Cancelled, message)
    }

    pub fn timeout() -> Self {
        Self::new(ErrorCode::Timeout, "Read timed out")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())?;
        if self.delivery_unknown() {
            f.write_str(" (delivery unknown)")?;
        }
        if let Some(code) = self.detail.os_error {
            write!(f, " (OS error {code})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;
