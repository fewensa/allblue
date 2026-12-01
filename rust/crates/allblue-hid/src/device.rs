use crate::report_queue::{lock, Reports};
use crate::{
    ALLBlueHidInfo, HidDeviceWatcher, HidError, HidErrorCode, HidReportWatcher, HidResult,
    HidWatcher,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) trait Transport: Send + Sync {
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize>;
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()>;
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize>;
}

struct Handle {
    transport: Mutex<Option<Arc<dyn Transport>>>,
    reports: Arc<Reports>,
}

impl Handle {
    fn close(&self) {
        let transport = lock(&self.transport).take();
        self.reports.close(HidError::disconnected());
        drop(transport);
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
pub struct ALLBlueHidDevice(Arc<Handle>);

impl ALLBlueHidDevice {
    pub(crate) fn new(reports: Arc<Reports>, transport: Arc<dyn Transport>) -> Self {
        Self(Arc::new(Handle {
            transport: Mutex::new(Some(transport)),
            reports,
        }))
    }

    fn transport(&self) -> HidResult<Arc<dyn Transport>> {
        self.0.reports.check()?;
        lock(&self.0.transport)
            .clone()
            .ok_or_else(HidError::disconnected)
    }

    pub fn devices(
        filter: Option<impl Fn(&ALLBlueHidInfo) -> bool>,
    ) -> HidResult<Vec<ALLBlueHidInfo>> {
        #[cfg(target_os = "linux")]
        {
            let mut devices = crate::backend::linux_hidraw::devices()?;
            if let Some(filter) = filter {
                devices.retain(filter);
            }
            Ok(devices)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = filter;
            Err(HidError::new(
                HidErrorCode::Unsupported,
                "HID discovery unavailable",
            ))
        }
    }

    pub fn discover(
        filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
    ) -> HidResult<HidDeviceWatcher> {
        #[cfg(target_os = "linux")]
        {
            crate::backend::linux_hidraw::discover(filter)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = filter;
            Err(HidError::new(
                HidErrorCode::Unsupported,
                "HID discovery unavailable",
            ))
        }
    }

    pub fn open(info: &ALLBlueHidInfo) -> HidResult<Self> {
        #[cfg(target_os = "linux")]
        {
            crate::backend::linux_hidraw::open(info, Reports::new(crate::report_queue::CAPACITY))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = info;
            Err(HidError::new(
                HidErrorCode::Unsupported,
                "HID transport unavailable",
            ))
        }
    }

    pub fn write_output_report(&self, report_id: u8, data: &[u8]) -> HidResult<usize> {
        self.transport()?.output(report_id, data)
    }

    pub fn read_input_report(
        &self,
        buf: &mut [u8],
        timeout: Option<Duration>,
    ) -> HidResult<(u8, usize)> {
        self.0
            .reports
            .reads
            .take(timeout, |report| {
                let out = buf.get_mut(..report.payload.len()).ok_or_else(|| {
                    HidError::new(HidErrorCode::PacketTooBig, "input buffer too small")
                })?;
                out.copy_from_slice(&report.payload);
                Ok((report.report_id, out.len()))
            })
            .map(|(value, _)| value)
    }

    pub fn clear_read_buffer(&self) -> HidResult<()> {
        self.0.reports.check()?;
        self.0.reports.reads.clear();
        Ok(())
    }

    pub fn send_feature_report(&self, report_id: u8, data: &[u8]) -> HidResult<()> {
        self.transport()?.send_feature(report_id, data)
    }
    pub fn get_feature_report(&self, report_id: u8, buf: &mut [u8]) -> HidResult<usize> {
        self.transport()?.get_feature(report_id, buf)
    }

    pub fn watch_input_reports(&self) -> HidReportWatcher {
        HidWatcher {
            queue: self.0.reports.watch(),
            _subscription: None,
        }
    }

    pub fn close(&self) -> HidResult<()> {
        self.0.close();
        Ok(())
    }
}
