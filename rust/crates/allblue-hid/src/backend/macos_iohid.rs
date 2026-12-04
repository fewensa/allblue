//! IOHID carries the ID in numbered reports and omits the prefix for ID zero.
use super::framing::numbered;
use crate::device::Transport;
use crate::report_queue::Reports;
use crate::HidDeviceWatcher;
use crate::{ALLBlueHidDevice, ALLBlueHidInfo, HidError, HidErrorCode, HidReport, HidResult};
use allblue_pal::apple::{self, iohid::Session};
use std::sync::Arc;

pub fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    Ok(apple::devices()?
        .into_iter()
        .map(ALLBlueHidInfo::from)
        .collect())
}

pub(crate) fn open(
    device: &ALLBlueHidInfo,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    let sink = reports.clone();
    let session = Session::open(device.path.clone(), move |input| match input {
        Some((report_id, payload)) => sink.publish(HidReport {
            report_id,
            payload: Arc::from(payload),
        }),
        None => sink.close(HidError::disconnected()),
    })
    .inspect_err(|err| {
        // Session reports kIOReturnExclusiveAccess from IOHIDDeviceOpen as ResourceBusy.
        *transient = err.kind() == std::io::ErrorKind::ResourceBusy;
    })?;
    Ok(ALLBlueHidDevice::new(reports, Arc::new(Mac(session))))
}
struct Mac(Session);
impl Transport for Mac {
    fn output_capabilities(&self) -> crate::HidOutputCapabilities {
        crate::HidOutputCapabilities {
            confirmation: crate::HidWriteConfirmation::OsAccepted,
            observes_submission: false,
        }
    }

    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        self.0.set_report(false, id, numbered(id, data))?;
        Ok(data.len())
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        self.0.set_report(true, id, numbered(id, data))?;
        Ok(())
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        let mut raw = vec![0; buf.len() + usize::from(id != 0)];
        if id != 0 {
            raw[0] = id;
        }
        let raw = self.0.get_feature(id, raw)?;
        let payload = if id == 0 {
            &raw[..]
        } else {
            raw.strip_prefix(&[id])
                .ok_or_else(|| HidError::new(HidErrorCode::Io, "Unexpected feature report ID"))?
        };
        buf[..payload.len()].copy_from_slice(payload);
        Ok(payload.len())
    }
}

pub(crate) fn discover(
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    let queue = crate::report_queue::Queue::new(crate::report_queue::CAPACITY);
    let sink = queue.clone();
    let session = apple::iohid::discover(move |collection| {
        let device = ALLBlueHidInfo::from(collection);
        if filter.as_ref().is_none_or(|f| f(&device)) {
            sink.push(device);
        }
    })?;
    Ok(crate::HidWatcher {
        queue,
        _subscription: Some(Box::new(session)),
    })
}
