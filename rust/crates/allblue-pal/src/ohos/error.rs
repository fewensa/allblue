use std::fmt;

/// Status values from the pure-C host ABI, independent of channel types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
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

#[derive(Clone, Debug)]
pub struct Error {
    code: ErrorCode,
    message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }

    pub fn disconnected() -> Self {
        Self::new(ErrorCode::Disconnected, "HarmonyOS host handle is closed")
    }

    pub fn timeout() -> Self {
        Self::new(ErrorCode::Timeout, "HarmonyOS host call timed out")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
