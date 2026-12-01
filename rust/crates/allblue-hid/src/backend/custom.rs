use crate::report_queue::{Reports, CAPACITY};
use crate::{ALLBlueHidDevice, HidError, HidReport, HidResult, HidTransport};
use std::sync::Arc;

/// Push complete input reports into the same bounded queues used by native devices.
#[derive(Clone)]
pub struct HidInputSink(Arc<Reports>);

impl HidInputSink {
    pub fn input(&self, id: u8, payload: &[u8]) -> HidResult<()> {
        self.0.check()?;
        self.0.publish(HidReport {
            report_id: id,
            payload: Arc::from(payload),
        });
        Ok(())
    }
    pub fn disconnect(&self) {
        self.0.close(HidError::disconnected());
    }
}

impl ALLBlueHidDevice {
    /// Bind an independent driver to a device and its input sink.
    pub fn open_custom(driver: Arc<dyn HidTransport>) -> (Self, HidInputSink) {
        let reports = Reports::new(CAPACITY);
        (Self::new(reports.clone(), driver), HidInputSink(reports))
    }
}
