use crate::report_queue::Reports;
use crate::{
    ALLBlueHidDevice, ALLBlueHidInfo, HidDeviceWatcher, HidError, HidErrorCode, HidResult,
};
use std::sync::Arc;

fn unsupported() -> HidError {
    HidError::new(
        HidErrorCode::Unsupported,
        "Native HID unavailable on this system",
    )
}
pub(crate) fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    Err(unsupported())
}
pub(crate) fn discover(
    _: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    Err(unsupported())
}
pub(crate) fn open(
    _: &ALLBlueHidInfo,
    _: Arc<Reports>,
    _: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    Err(unsupported())
}
