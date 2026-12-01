use std::fmt;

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
}

#[derive(Debug, Clone)]
pub struct Error {
    code: ErrorCode,
    message: Box<str>,
    os_error: Option<i32>,
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<Box<str>>) -> Self {
        Self {
            code,
            message: message.into(),
            os_error: None,
        }
    }

    pub fn with_os_error(mut self, os_error: i32) -> Self {
        self.os_error = Some(os_error);
        self
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }
    pub fn message(&self) -> &str {
        &self.message
    }
    pub fn os_error(&self) -> Option<i32> {
        self.os_error
    }

    pub fn disconnected() -> Self {
        Self::new(ErrorCode::Disconnected, "Device disconnected")
    }

    pub fn timeout() -> Self {
        Self::new(ErrorCode::Timeout, "Read timed out")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())?;
        if let Some(code) = self.os_error {
            write!(f, " (OS error {code})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;
