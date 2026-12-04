use crate::{ALLBlueHidDevice, ALLBlueHidInfo, HidError, HidErrorCode, HidResult};
use allblue_open::{OpenError, RetryControl};
use std::time::Duration;

pub use allblue_open::OpenRetry;

/// Start before permission or selection. The same deadline covers every attempt.
#[derive(Clone)]
pub struct HidOpenControl(RetryControl);

impl From<OpenError> for HidError {
    fn from(error: OpenError) -> Self {
        let code = match error {
            OpenError::InvalidPolicy | OpenError::DeadlineOutOfRange => HidErrorCode::InvalidArg,
            OpenError::Cancelled => HidErrorCode::Cancelled,
            OpenError::Timeout => HidErrorCode::Timeout,
            OpenError::WorkerPanicked => HidErrorCode::Internal,
            OpenError::Spawn(_) => HidErrorCode::Io,
        };
        Self {
            code,
            message: error.to_string(),
            os_error: None,
        }
    }
}

impl HidOpenControl {
    pub fn new(retry: Option<OpenRetry>) -> HidResult<Self> {
        Ok(Self(RetryControl::new(retry)?))
    }
    pub fn remaining(&self) -> HidResult<Option<Duration>> {
        Ok(self.0.remaining()?)
    }
    pub fn cancel(&self) {
        self.0.cancel();
    }

    fn acquire<T: Send + 'static>(
        &self,
        mut open: impl FnMut(&mut bool) -> HidResult<T> + Send + 'static,
    ) -> HidResult<T> {
        self.0.run(move |_| {
            let mut transient = false;
            open(&mut transient).map_err(|mut error| {
                if transient {
                    error.code = HidErrorCode::Busy;
                }
                (error, transient)
            })
        })
    }

    /// Resolve once, then retry only this selected collection.
    pub fn open(&self, id_or_path: &str) -> HidResult<ALLBlueHidDevice> {
        let key = id_or_path.to_owned();
        let info = self
            .0
            .run(move |_| {
                crate::backend::platform::devices()
                    .map(|list| list.into_iter().find(|d| d.path == key || d.id == key))
                    .map_err(|error| (error, false))
            })?
            .ok_or_else(|| HidError::new(HidErrorCode::NotFound, "HID device not found"))?;
        ALLBlueHidDevice::open_with_control(&info, self)
    }

    #[cfg(target_os = "android")]
    pub fn open_android_fd(
        &self,
        fd: std::os::fd::OwnedFd,
        interface_number: u8,
    ) -> HidResult<ALLBlueHidDevice> {
        use std::os::fd::AsFd;
        self.acquire(move |transient| {
            crate::backend::android_hid::open_fd_classified(fd.as_fd(), interface_number, transient)
        })
    }
}
impl ALLBlueHidDevice {
    pub fn open_with_retry(info: &ALLBlueHidInfo, retry: OpenRetry) -> HidResult<Self> {
        Self::open_with_control(info, &HidOpenControl::new(Some(retry))?)
    }

    pub fn open_with_control(info: &ALLBlueHidInfo, control: &HidOpenControl) -> HidResult<Self> {
        let info = info.clone();
        control.acquire(move |transient| {
            crate::backend::platform::open(
                &info,
                crate::report_queue::Reports::new(crate::report_queue::CAPACITY),
                transient,
            )
        })
    }
}

#[cfg(test)]
#[path = "../tests/unit/open_control.rs"]
mod tests;
