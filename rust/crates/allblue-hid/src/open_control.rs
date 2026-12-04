use crate::{ALLBlueHidDevice, ALLBlueHidInfo, HidError, HidErrorCode, HidResult};
use allblue_core::{Error, ErrorCode, OpenControl};
use std::time::Duration;

pub use allblue_core::OpenRetry;

/// Start before permission or selection. The same deadline covers every attempt.
#[derive(Clone)]
pub struct HidOpenControl(OpenControl);

fn control_error(error: Error) -> HidError {
    let code = match error.code() {
        ErrorCode::InvalidArg => HidErrorCode::InvalidArg,
        ErrorCode::Busy => HidErrorCode::Busy,
        ErrorCode::Timeout => HidErrorCode::Timeout,
        ErrorCode::Cancelled => HidErrorCode::Cancelled,
        ErrorCode::Io => HidErrorCode::Io,
        _ => HidErrorCode::Internal,
    };
    HidError {
        code,
        message: error.message().into(),
        os_error: error.os_error(),
    }
}

impl HidOpenControl {
    pub fn new(retry: Option<OpenRetry>) -> HidResult<Self> {
        OpenControl::new(retry).map(Self).map_err(control_error)
    }
    pub fn remaining(&self) -> HidResult<Option<Duration>> {
        self.0.remaining().map_err(control_error)
    }
    pub fn cancel(&self) {
        self.0.cancel();
    }

    fn acquire<T: Send + 'static>(
        &self,
        mut open: impl FnMut(&mut bool) -> HidResult<T> + Send + 'static,
    ) -> HidResult<T> {
        self.0
            .run(true, move |_| {
                let mut transient = false;
                match open(&mut transient) {
                    Err(err) if transient => {
                        let mut failure =
                            Error::new(ErrorCode::Busy, err.message).with_transient_open();
                        if let Some(os) = err.os_error {
                            failure = failure.with_os_error(os);
                        }
                        Err(failure)
                    }
                    terminal => Ok(terminal),
                }
            })
            .map_err(control_error)?
    }

    /// Resolve once, then retry only this selected collection.
    pub fn open(&self, id_or_path: &str) -> HidResult<ALLBlueHidDevice> {
        let key = id_or_path.to_owned();
        let info = self.0.run(false, move |_| {
            Ok(crate::backend::platform::devices()
                .map(|list| list.into_iter().find(|d| d.path == key || d.id == key)))
        });
        let info = info
            .map_err(control_error)??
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
