use crate::{Error, ErrorCode, Result};
use allblue_open::{OpenError, RetryControl};
use std::time::Duration;

pub use allblue_open::OpenRetry;

/// Create before authorization, then pass the same control to the prepared open.
#[derive(Clone)]
pub struct OpenControl(RetryControl);

impl From<OpenError> for Error {
    fn from(error: OpenError) -> Self {
        let code = match error {
            OpenError::InvalidPolicy | OpenError::DeadlineOutOfRange => ErrorCode::InvalidArg,
            OpenError::Cancelled => ErrorCode::Cancelled,
            OpenError::Timeout => ErrorCode::Timeout,
            OpenError::WorkerPanicked => ErrorCode::Internal,
            OpenError::Spawn(_) => ErrorCode::Io,
        };
        Error::new(code, error.to_string())
    }
}

impl OpenControl {
    pub fn new(retry: Option<OpenRetry>) -> Result<Self> {
        Ok(Self(RetryControl::new(retry)?))
    }

    pub fn cancel(&self) {
        self.0.cancel();
    }

    pub fn remaining(&self) -> Result<Option<Duration>> {
        Ok(self.0.remaining()?)
    }

    /// Run owned, repeatable attempts on a worker. Cancellation never re-enters
    /// an in-flight attempt. A success after the caller leaves is dropped there.
    pub fn run<T: Send + 'static>(
        &self,
        repeatable: bool,
        mut attempt: impl FnMut(Option<Duration>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.0.run(move |remaining| {
            attempt(remaining).map_err(|error| {
                let retry = repeatable && error.is_transient_open();
                (error, retry)
            })
        })
    }
}
