use crate::twins::faults::{TwinError, TwinResult};
use std::collections::{BTreeMap, VecDeque};

pub const HID_VENDOR_USAGE_PAGE: u16 = 0xFF00;
pub const HID_DEFAULT_USAGE: u16 = 0x0001;
pub const HID_DEFAULT_VID: u16 = 0x1209;
pub const HID_UNNUMBERED_PID: u16 = 0x1400;
pub const HID_NUMBERED_PID: u16 = 0x1401;

pub const HID_UNNUMBERED_INPUT_LEN: usize = 64;
pub const HID_UNNUMBERED_OUTPUT_LEN: usize = 64;
pub const HID_UNNUMBERED_FEATURE_LEN: usize = 32;

pub const HID_NUMBERED_INPUT_ID: u8 = 0x01;
pub const HID_NUMBERED_INPUT_LEN: usize = 16;
pub const HID_NUMBERED_OUTPUT_ID: u8 = 0x02;
pub const HID_NUMBERED_OUTPUT_LEN: usize = 32;
pub const HID_NUMBERED_FEATURE_ID: u8 = 0x05;
pub const HID_NUMBERED_FEATURE_LEN: usize = 64;

/// Standard unnumbered HID Report Descriptor (no `0x85` Report ID items):
/// Usage Page `0xFF00`, Usage `0x01`, Application Collection:
/// - Input: 64 bytes
/// - Output: 64 bytes
/// - Feature: 32 bytes
pub const HID_UNNUMBERED_DESCRIPTOR: &[u8] = &[
    0x06, 0x00, 0xFF, // Usage Page (Vendor Defined 0xFF00)
    0x09, 0x01, // Usage (0x01)
    0xA1, 0x01, // Collection (Application)
    0x15, 0x00, // Logical Minimum (0)
    0x26, 0xFF, 0x00, // Logical Maximum (255)
    0x75, 0x08, // Report Size (8)
    0x95, 0x40, // Report Count (64)
    0x09, 0x01, // Usage (0x01)
    0x81, 0x02, // Input (Data, Var, Abs)
    0x95, 0x40, // Report Count (64)
    0x09, 0x02, // Usage (0x02)
    0x91, 0x02, // Output (Data, Var, Abs)
    0x95, 0x20, // Report Count (32)
    0x09, 0x03, // Usage (0x03)
    0xB1, 0x02, // Feature (Data, Var, Abs)
    0xC0, // End Collection
];

/// Standard numbered HID Report Descriptor (`0x85` Report ID items):
/// Usage Page `0xFF00`, Usage `0x01`, Application Collection:
/// - Report ID `0x01` Input: 16 bytes
/// - Report ID `0x02` Output: 32 bytes
/// - Report ID `0x05` Feature: 64 bytes
pub const HID_NUMBERED_DESCRIPTOR: &[u8] = &[
    0x06, 0x00, 0xFF, // Usage Page (Vendor Defined 0xFF00)
    0x09, 0x01, // Usage (0x01)
    0xA1, 0x01, // Collection (Application)
    0x15, 0x00, // Logical Minimum (0)
    0x26, 0xFF, 0x00, // Logical Maximum (255)
    0x75, 0x08, // Report Size (8)
    0x85, 0x01, // Report ID (0x01)
    0x95, 0x10, // Report Count (16)
    0x09, 0x01, // Usage (0x01)
    0x81, 0x02, // Input (Data, Var, Abs)
    0x85, 0x02, // Report ID (0x02)
    0x95, 0x20, // Report Count (32)
    0x09, 0x02, // Usage (0x02)
    0x91, 0x02, // Output (Data, Var, Abs)
    0x85, 0x05, // Report ID (0x05)
    0x95, 0x40, // Report Count (64)
    0x09, 0x05, // Usage (0x05)
    0xB1, 0x02, // Feature (Data, Var, Abs)
    0xC0, // End Collection
];

/// Normalized HID report frame separating `report_id` from pure payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidReportFrame {
    pub report_id: u8,
    pub payload: Vec<u8>,
}

/// Deterministic unnumbered (`Report ID = 0x00`) HID device twin.
#[derive(Debug, Clone)]
pub struct HidUnnumbered0x00Twin {
    vid: u16,
    pid: u16,
    serial_number: String,
    connected: bool,
    input_queue: VecDeque<Vec<u8>>,
    received_outputs: Vec<HidReportFrame>,
    feature_report: Vec<u8>,
    echo_output_to_input: bool,
}

impl HidUnnumbered0x00Twin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        Self {
            vid: HID_DEFAULT_VID,
            pid: HID_UNNUMBERED_PID,
            serial_number: serial_number.into(),
            connected: true,
            input_queue: VecDeque::new(),
            received_outputs: Vec::new(),
            feature_report: vec![0; HID_UNNUMBERED_FEATURE_LEN],
            echo_output_to_input: false,
        }
    }

    pub const fn vid(&self) -> u16 {
        self.vid
    }

    pub const fn pid(&self) -> u16 {
        self.pid
    }

    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    pub const fn is_numbered(&self) -> bool {
        false
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub const fn report_descriptor(&self) -> &'static [u8] {
        HID_UNNUMBERED_DESCRIPTOR
    }

    pub const fn max_input_len(&self) -> usize {
        HID_UNNUMBERED_INPUT_LEN
    }

    pub const fn max_output_len(&self) -> usize {
        HID_UNNUMBERED_OUTPUT_LEN
    }

    pub const fn max_feature_len(&self) -> usize {
        HID_UNNUMBERED_FEATURE_LEN
    }

    pub fn received_outputs(&self) -> &[HidReportFrame] {
        &self.received_outputs
    }

    pub fn set_echo_output_to_input(&mut self, enabled: bool) {
        self.echo_output_to_input = enabled;
    }

    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    /// Enqueues an Input report from the virtual device (must use `report_id == 0x00`).
    pub fn queue_input_report(&mut self, report_id: u8, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if report_id != 0x00 {
            return Err(TwinError::InvalidReportId(report_id));
        }
        if payload.len() > HID_UNNUMBERED_INPUT_LEN {
            return Err(TwinError::PacketTooBig {
                len: payload.len(),
                max: HID_UNNUMBERED_INPUT_LEN,
            });
        }
        let mut padded = vec![0u8; HID_UNNUMBERED_INPUT_LEN];
        padded[..payload.len()].copy_from_slice(payload);
        self.input_queue.push_back(padded);
        Ok(())
    }

    /// Pops the next raw wire Input report (no leading report ID byte for unnumbered HID).
    pub fn pop_input_report_wire(&mut self) -> TwinResult<Option<Vec<u8>>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        Ok(self.input_queue.pop_front())
    }

    /// Pops the next Input report normalized to `(report_id = 0x00, pure_payload)`.
    pub fn pop_input_report_normalized(&mut self) -> TwinResult<Option<HidReportFrame>> {
        Ok(self.pop_input_report_wire()?.map(|payload| HidReportFrame {
            report_id: 0x00,
            payload,
        }))
    }

    /// Handles a wire Output report (either raw `<= 64 B` payload or `[0x00, payload...]`).
    pub fn handle_output_report_wire(&mut self, wire_bytes: &[u8]) -> TwinResult<HidReportFrame> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let payload = if wire_bytes.len() == HID_UNNUMBERED_OUTPUT_LEN + 1 {
            if wire_bytes[0] != 0x00 {
                return Err(TwinError::InvalidReportId(wire_bytes[0]));
            }
            &wire_bytes[1..]
        } else if wire_bytes.len() <= HID_UNNUMBERED_OUTPUT_LEN {
            wire_bytes
        } else {
            return Err(TwinError::PacketTooBig {
                len: wire_bytes.len(),
                max: HID_UNNUMBERED_OUTPUT_LEN,
            });
        };
        let frame = HidReportFrame {
            report_id: 0x00,
            payload: payload.to_vec(),
        };
        self.received_outputs.push(frame.clone());
        if self.echo_output_to_input {
            self.queue_input_report(0x00, payload)?;
        }
        Ok(frame)
    }

    pub fn set_feature_report(&mut self, report_id: u8, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if report_id != 0x00 {
            return Err(TwinError::InvalidReportId(report_id));
        }
        if payload.len() > HID_UNNUMBERED_FEATURE_LEN {
            return Err(TwinError::PacketTooBig {
                len: payload.len(),
                max: HID_UNNUMBERED_FEATURE_LEN,
            });
        }
        let mut stored = vec![0u8; HID_UNNUMBERED_FEATURE_LEN];
        stored[..payload.len()].copy_from_slice(payload);
        self.feature_report = stored;
        Ok(())
    }

    /// Handles a raw `SET_FEATURE` wire buffer (`[0x00, payload...]` or pure `payload`).
    pub fn handle_set_feature_wire(&mut self, wire_bytes: &[u8]) -> TwinResult<()> {
        if wire_bytes.len() == HID_UNNUMBERED_FEATURE_LEN + 1 {
            self.set_feature_report(wire_bytes[0], &wire_bytes[1..])
        } else {
            self.set_feature_report(0x00, wire_bytes)
        }
    }

    pub fn get_feature_report(&self, report_id: u8) -> TwinResult<HidReportFrame> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if report_id != 0x00 {
            return Err(TwinError::InvalidReportId(report_id));
        }
        Ok(HidReportFrame {
            report_id: 0x00,
            payload: self.feature_report.clone(),
        })
    }

    /// Returns the raw wire `GET_FEATURE` buffer (pure payload for unnumbered HID).
    pub fn handle_get_feature_wire(&self, report_id: u8) -> TwinResult<Vec<u8>> {
        Ok(self.get_feature_report(report_id)?.payload)
    }
}

/// Deterministic numbered HID device twin supporting Report IDs `0x01` (Input 16 B),
/// `0x02` (Output 32 B), and `0x05` (Feature 64 B).
#[derive(Debug, Clone)]
pub struct HidNumberedTwin {
    vid: u16,
    pid: u16,
    serial_number: String,
    connected: bool,
    input_queue: VecDeque<HidReportFrame>,
    received_outputs: Vec<HidReportFrame>,
    feature_reports: BTreeMap<u8, Vec<u8>>,
    echo_output_to_input: bool,
}

impl HidNumberedTwin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        let mut feature_reports = BTreeMap::new();
        feature_reports.insert(HID_NUMBERED_FEATURE_ID, vec![0; HID_NUMBERED_FEATURE_LEN]);
        Self {
            vid: HID_DEFAULT_VID,
            pid: HID_NUMBERED_PID,
            serial_number: serial_number.into(),
            connected: true,
            input_queue: VecDeque::new(),
            received_outputs: Vec::new(),
            feature_reports,
            echo_output_to_input: false,
        }
    }

    pub const fn vid(&self) -> u16 {
        self.vid
    }

    pub const fn pid(&self) -> u16 {
        self.pid
    }

    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    pub const fn is_numbered(&self) -> bool {
        true
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub const fn report_descriptor(&self) -> &'static [u8] {
        HID_NUMBERED_DESCRIPTOR
    }

    pub const fn max_input_len(&self) -> usize {
        HID_NUMBERED_INPUT_LEN
    }

    pub const fn max_output_len(&self) -> usize {
        HID_NUMBERED_OUTPUT_LEN
    }

    pub const fn max_feature_len(&self) -> usize {
        HID_NUMBERED_FEATURE_LEN
    }

    pub fn received_outputs(&self) -> &[HidReportFrame] {
        &self.received_outputs
    }

    pub fn set_echo_output_to_input(&mut self, enabled: bool) {
        self.echo_output_to_input = enabled;
    }

    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    /// Enqueues an Input report for Report ID `0x01` (16 B payload).
    pub fn queue_input_report(&mut self, report_id: u8, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if report_id != HID_NUMBERED_INPUT_ID {
            return Err(TwinError::InvalidReportId(report_id));
        }
        if payload.len() > HID_NUMBERED_INPUT_LEN {
            return Err(TwinError::PacketTooBig {
                len: payload.len(),
                max: HID_NUMBERED_INPUT_LEN,
            });
        }
        let mut padded = vec![0u8; HID_NUMBERED_INPUT_LEN];
        padded[..payload.len()].copy_from_slice(payload);
        self.input_queue.push_back(HidReportFrame {
            report_id,
            payload: padded,
        });
        Ok(())
    }

    /// Pops the next raw wire Input report `[report_id, payload...]`.
    pub fn pop_input_report_wire(&mut self) -> TwinResult<Option<Vec<u8>>> {
        Ok(self.pop_input_report_normalized()?.map(|frame| {
            let mut wire = Vec::with_capacity(1 + frame.payload.len());
            wire.push(frame.report_id);
            wire.extend_from_slice(&frame.payload);
            wire
        }))
    }

    /// Pops the next Input report normalized to `(report_id, pure_payload)`.
    pub fn pop_input_report_normalized(&mut self) -> TwinResult<Option<HidReportFrame>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        Ok(self.input_queue.pop_front())
    }

    /// Handles a raw wire Output report `[0x02, payload...]` (up to 32 B payload).
    pub fn handle_output_report_wire(&mut self, wire_bytes: &[u8]) -> TwinResult<HidReportFrame> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let (&report_id, payload) = wire_bytes
            .split_first()
            .ok_or_else(|| TwinError::InvalidArgument("empty numbered HID report".into()))?;
        if report_id != HID_NUMBERED_OUTPUT_ID {
            return Err(TwinError::InvalidReportId(report_id));
        }
        if payload.len() > HID_NUMBERED_OUTPUT_LEN {
            return Err(TwinError::PacketTooBig {
                len: payload.len(),
                max: HID_NUMBERED_OUTPUT_LEN,
            });
        }
        let frame = HidReportFrame {
            report_id,
            payload: payload.to_vec(),
        };
        self.received_outputs.push(frame.clone());
        if self.echo_output_to_input {
            let echo_len = payload.len().min(HID_NUMBERED_INPUT_LEN);
            self.queue_input_report(HID_NUMBERED_INPUT_ID, &payload[..echo_len])?;
        }
        Ok(frame)
    }

    pub fn set_feature_report(&mut self, report_id: u8, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if report_id != HID_NUMBERED_FEATURE_ID {
            return Err(TwinError::InvalidReportId(report_id));
        }
        if payload.len() > HID_NUMBERED_FEATURE_LEN {
            return Err(TwinError::PacketTooBig {
                len: payload.len(),
                max: HID_NUMBERED_FEATURE_LEN,
            });
        }
        let mut stored = vec![0u8; HID_NUMBERED_FEATURE_LEN];
        stored[..payload.len()].copy_from_slice(payload);
        self.feature_reports.insert(report_id, stored);
        Ok(())
    }

    /// Handles a raw `SET_FEATURE` wire buffer `[0x05, payload...]`.
    pub fn handle_set_feature_wire(&mut self, wire_bytes: &[u8]) -> TwinResult<()> {
        let (&report_id, payload) = wire_bytes.split_first().ok_or_else(|| {
            TwinError::InvalidArgument("empty numbered HID feature report".into())
        })?;
        self.set_feature_report(report_id, payload)
    }

    pub fn get_feature_report(&self, report_id: u8) -> TwinResult<HidReportFrame> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let payload = self
            .feature_reports
            .get(&report_id)
            .ok_or(TwinError::InvalidReportId(report_id))?;
        Ok(HidReportFrame {
            report_id,
            payload: payload.clone(),
        })
    }

    /// Returns the raw wire `GET_FEATURE` buffer `[report_id, payload...]`.
    pub fn handle_get_feature_wire(&self, report_id: u8) -> TwinResult<Vec<u8>> {
        let frame = self.get_feature_report(report_id)?;
        let mut wire = Vec::with_capacity(1 + frame.payload.len());
        wire.push(frame.report_id);
        wire.extend_from_slice(&frame.payload);
        Ok(wire)
    }
}
