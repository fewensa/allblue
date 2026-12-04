//! Windows uses a report ID byte in every buffer and pads writes to the collection's size.
use super::framing::padded;
pub(crate) use super::polling::discover;

use crate::device::Transport;
use crate::report_queue::Reports;
use crate::{ALLBlueHidDevice, ALLBlueHidInfo, HidError, HidErrorCode, HidReport, HidResult};
use allblue_pal::windows::{hid, CancelToken, Win32OverlappedStream};
use std::os::windows::io::AsHandle;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

pub fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    Ok(hid::devices()?
        .into_iter()
        .map(ALLBlueHidInfo::from)
        .collect())
}
struct Windows {
    stream: Arc<Win32OverlappedStream>,
    stop: Arc<CancelToken>,
    reader: Option<JoinHandle<()>>,
    lengths: [usize; 3],
}
impl Drop for Windows {
    fn drop(&mut self) {
        let _ = self.stop.cancel();
        if let Some(reader) = self.reader.take() {
            if reader.thread().id() != thread::current().id() {
                let _ = reader.join();
            }
        }
    }
}

pub(crate) fn open(
    device: &ALLBlueHidInfo,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    // Re-query native lengths: zero means an unsupported report type, one is a valid ID-only report.
    let c = hid::devices()?
        .into_iter()
        .find(|c| c.path == device.path)
        .ok_or_else(|| HidError::new(HidErrorCode::NotFound, "HID collection disappeared"))?;
    let stream = Arc::new(
        Win32OverlappedStream::open(&c.path, true, true).inspect_err(|err| {
            // CreateFileW returned ERROR_SHARING_VIOLATION before acquiring the handle.
            *transient = err.os_code == Some(32);
        })?,
    );
    let stop = Arc::new(CancelToken::new()?);
    let n = c.lengths[0];
    let reader = if n > 0 {
        let (io, cancel, queue) = (stream.clone(), stop.clone(), reports.clone());
        Some(
            thread::Builder::new()
                .name("hid-input".into())
                .spawn(move || {
                    let mut raw = vec![0; n];
                    loop {
                        match io.read(&mut raw, &cancel, None) {
                            Ok(n) if n != 0 => queue.publish(HidReport {
                                report_id: raw[0],
                                payload: Arc::from(&raw[1..n]),
                            }),
                            _ => {
                                queue.close(HidError::disconnected());
                                break;
                            }
                        }
                    }
                })?,
        )
    } else {
        None
    };
    Ok(ALLBlueHidDevice::new(
        reports,
        Arc::new(Windows {
            stream,
            stop,
            reader,
            lengths: c.lengths,
        }),
    ))
}

impl Transport for Windows {
    fn output_capabilities(&self) -> crate::HidOutputCapabilities {
        crate::HidOutputCapabilities {
            confirmation: crate::HidWriteConfirmation::OsAccepted,
            observes_submission: true,
        }
    }

    fn cancel(&self) {
        let _ = self.stop.cancel();
    }
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        let raw = padded(self.lengths[1], id, data)?;
        if self.stream.write(&raw, &self.stop, None)? != raw.len() {
            return Err(HidError::new(HidErrorCode::Io, "Short HID report write"));
        }
        Ok(data.len())
    }
    fn output_tracked(
        &self,
        id: u8,
        data: &[u8],
        op: &mut crate::HidOutputControl<'_>,
    ) -> HidResult<usize> {
        let raw = padded(self.lengths[1], id, data)?;
        op.check()?;
        let n = self
            .stream
            .write_tracked(&raw, &self.stop, None, op.cancel_flag(), &mut || {
                op.submitted()
            })?;
        if n != raw.len() {
            op.confirm_prefix(n.saturating_sub(1).min(data.len()));
            return Err(HidError::new(
                HidErrorCode::Io,
                "Short padded HID output report",
            ));
        }
        Ok(data.len())
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        hid::set_feature(self.stream.as_handle(), &padded(self.lengths[2], id, data)?)?;
        Ok(())
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        let mut raw = padded(self.lengths[2], id, &[])?;
        let dest = buf
            .get_mut(..raw.len() - 1)
            .ok_or_else(|| HidError::new(HidErrorCode::PacketTooBig, "Feature buffer too small"))?;
        hid::get_feature(self.stream.as_handle(), &mut raw)?;
        if raw[0] != id {
            return Err(HidError::new(
                HidErrorCode::Io,
                "Unexpected feature report ID",
            ));
        }
        dest.copy_from_slice(&raw[1..]);
        Ok(dest.len())
    }
}
