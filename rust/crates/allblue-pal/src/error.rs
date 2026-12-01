use std::{fmt, io};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PalError {
    pub os_code: Option<i32>,
    pub context: &'static str,
}

impl PalError {
    pub fn new(context: &'static str) -> Self {
        Self {
            context,
            os_code: None,
        }
    }

    pub fn from_io(context: &'static str, error: io::Error) -> Self {
        Self {
            context,
            os_code: error.raw_os_error(),
        }
    }
}

impl fmt::Display for PalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.context)?;
        if let Some(code) = self.os_code {
            write!(f, ": {}", io::Error::from_raw_os_error(code))?;
        }
        Ok(())
    }
}

impl std::error::Error for PalError {}
