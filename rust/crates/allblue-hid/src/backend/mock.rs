//! An in-memory connection with explicit input, output and disconnect controls.
use crate::device::Transport;
use crate::report_queue::{lock, Reports, CAPACITY};
use crate::{ALLBlueHidDevice, HidError, HidErrorCode, HidReport, HidResult};
use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Memory {
    outputs: Mutex<VecDeque<HidReport>>,
    features: Mutex<BTreeMap<u8, Vec<u8>>>,
}

impl Transport for Memory {
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        lock(&self.outputs).push_back(HidReport {
            report_id: id,
            payload: Arc::from(data),
        });
        Ok(data.len())
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        lock(&self.features).insert(id, data.to_vec());
        Ok(())
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        let features = lock(&self.features);
        let data = features
            .get(&id)
            .ok_or_else(|| HidError::new(HidErrorCode::NotFound, "unknown feature report"))?;
        let out = buf
            .get_mut(..data.len())
            .ok_or_else(|| HidError::new(HidErrorCode::PacketTooBig, "feature buffer too small"))?;
        out.copy_from_slice(data);
        Ok(data.len())
    }
}

/// Each pair owns an independent device, with no global registry or worker thread.
pub struct MockHidBackend {
    reports: Arc<Reports>,
    memory: Arc<Memory>,
}

impl MockHidBackend {
    pub fn pair(capacity: Option<NonZeroUsize>) -> (Self, ALLBlueHidDevice) {
        let reports = Reports::new(capacity.map_or(CAPACITY, NonZeroUsize::get));
        let memory = Arc::new(Memory::default());
        let device = ALLBlueHidDevice::new(reports.clone(), memory.clone());
        (Self { reports, memory }, device)
    }
    pub fn input(&self, id: u8, data: &[u8]) -> HidResult<()> {
        self.reports.check()?;
        self.reports.publish(HidReport {
            report_id: id,
            payload: Arc::from(data),
        });
        Ok(())
    }
    pub fn take_output(&self) -> Option<HidReport> {
        lock(&self.memory.outputs).pop_front()
    }
    pub fn disconnect(&self) {
        self.reports.close(HidError::disconnected());
    }
}
impl Drop for MockHidBackend {
    fn drop(&mut self) {
        self.disconnect();
    }
}
