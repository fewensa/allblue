use crate::twins::faults::{FragmentationPattern, TwinError, TwinResult};
use std::collections::VecDeque;

pub const SPP_STANDARD_UUID: &str = "00001101-0000-1000-8000-00805f9b34fb";
pub const SPP_CUSTOM_VENDOR_UUID: &str = "a11b1101-0000-1000-8000-00805f9b34fb";

/// Inbound-to-outbound framing behavior for `SppRfcommTwin`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SppMode {
    /// Echoes every byte written by the host back onto the RX stream.
    #[default]
    Echo,
    /// Buffers host writes until `delimiter`, then emits a registered reply (or framed echo).
    FramedCommandReply { delimiter: u8 },
    /// Consumes host writes without automatic replies (telemetry pushed explicitly).
    SinkOnly,
}

/// Deterministic firmware twin for Bluetooth Classic SPP / RFCOMM sessions.
#[derive(Debug, Clone)]
pub struct SppRfcommTwin {
    device_name: String,
    bd_addr: [u8; 6],
    rfcomm_channel: u8,
    sdp_uuids: Vec<String>,
    mode: SppMode,
    connected: bool,
    active_uuid: Option<String>,
    tx_log: Vec<u8>,
    frame_accumulator: Vec<u8>,
    command_replies: Vec<(Vec<u8>, Vec<u8>)>,
    rx_queue: VecDeque<u8>,
    fragmentation: FragmentationPattern,
    disconnect_after_tx_bytes: Option<usize>,
}

impl SppRfcommTwin {
    pub fn new(device_name: impl Into<String>, bd_addr: [u8; 6], rfcomm_channel: u8) -> Self {
        Self {
            device_name: device_name.into(),
            bd_addr,
            rfcomm_channel: rfcomm_channel.clamp(1, 30),
            sdp_uuids: vec![
                SPP_STANDARD_UUID.to_string(),
                SPP_CUSTOM_VENDOR_UUID.to_string(),
            ],
            mode: SppMode::Echo,
            connected: false,
            active_uuid: None,
            tx_log: Vec::new(),
            frame_accumulator: Vec::new(),
            command_replies: Vec::new(),
            rx_queue: VecDeque::new(),
            fragmentation: FragmentationPattern::None,
            disconnect_after_tx_bytes: None,
        }
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub const fn bd_addr(&self) -> [u8; 6] {
        self.bd_addr
    }

    pub const fn rfcomm_channel(&self) -> u8 {
        self.rfcomm_channel
    }

    pub fn sdp_uuids(&self) -> &[String] {
        &self.sdp_uuids
    }

    pub fn add_sdp_uuid(&mut self, uuid: impl Into<String>) {
        let candidate = uuid.into();
        if !self
            .sdp_uuids
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&candidate))
        {
            self.sdp_uuids.push(candidate);
        }
    }

    pub fn set_mode(&mut self, mode: SppMode) {
        self.mode = mode;
    }

    pub fn register_command_reply(&mut self, command: Vec<u8>, reply: Vec<u8>) {
        self.command_replies.push((command, reply));
    }

    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }

    pub fn set_disconnect_after_tx_bytes(&mut self, limit: Option<usize>) {
        self.disconnect_after_tx_bytes = limit;
    }

    /// Resolves SDP UUID and opens an RFCOMM connection on this twin.
    pub fn connect(&mut self, requested_uuid: &str) -> TwinResult<u8> {
        let matched = self
            .sdp_uuids
            .iter()
            .find(|u| u.eq_ignore_ascii_case(requested_uuid))
            .cloned()
            .ok_or_else(|| TwinError::InvalidUuid(requested_uuid.to_string()))?;
        self.connected = true;
        self.active_uuid = Some(matched);
        Ok(self.rfcomm_channel)
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn active_uuid(&self) -> Option<&str> {
        self.active_uuid.as_deref()
    }

    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    pub fn received_from_host(&self) -> &[u8] {
        &self.tx_log
    }

    pub fn pending_rx_len(&self) -> usize {
        self.rx_queue.len()
    }

    /// Pushes unsolicited telemetry bytes from the virtual peripheral to the host.
    pub fn push_unsolicited_telemetry(&mut self, data: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.rx_queue.extend(data.iter().copied());
        Ok(())
    }

    /// Ingests outbound bytes sent by the host over RFCOMM.
    pub fn write_from_host(&mut self, data: &[u8]) -> TwinResult<usize> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let mut accepted = data;
        let mut drop_after = false;
        if let Some(limit) = self.disconnect_after_tx_bytes {
            let remaining = limit.saturating_sub(self.tx_log.len());
            if data.len() >= remaining {
                accepted = &data[..remaining];
                drop_after = true;
            }
        }

        self.tx_log.extend_from_slice(accepted);
        match self.mode {
            SppMode::Echo => {
                self.rx_queue.extend(accepted.iter().copied());
            }
            SppMode::FramedCommandReply { delimiter } => {
                for &byte in accepted {
                    self.frame_accumulator.push(byte);
                    if byte == delimiter {
                        let frame = std::mem::take(&mut self.frame_accumulator);
                        if let Some((_, reply)) = self
                            .command_replies
                            .iter()
                            .find(|(cmd, _)| cmd.as_slice() == frame.as_slice())
                        {
                            self.rx_queue.extend(reply.iter().copied());
                        } else {
                            self.rx_queue.extend(frame.iter().copied());
                        }
                    }
                }
            }
            SppMode::SinkOnly => {}
        }

        if drop_after {
            self.connected = false;
            return Err(TwinError::Disconnected);
        }
        Ok(accepted.len())
    }

    /// Reads the next chunk queued for the host, applying configured fragmentation.
    ///
    /// Returns `Err(TwinError::Disconnected)` once disconnected and buffered data is drained
    /// (modeling RFCOMM `POLLHUP` / EOF wakeup).
    pub fn read_to_host(&mut self, max_len: usize) -> TwinResult<Vec<u8>> {
        if max_len == 0 {
            return Ok(Vec::new());
        }
        if self.rx_queue.is_empty() {
            return if self.connected {
                Ok(Vec::new())
            } else {
                Err(TwinError::Disconnected)
            };
        }
        let available = self.rx_queue.len().min(max_len);
        let take_len = match &mut self.fragmentation {
            FragmentationPattern::None => available,
            FragmentationPattern::Fixed(size) => available.min((*size).max(1)),
            FragmentationPattern::Sequence { sizes, cursor } => {
                if sizes.is_empty() {
                    available
                } else {
                    let step = sizes[*cursor % sizes.len()].max(1);
                    *cursor = (*cursor + 1) % sizes.len();
                    available.min(step)
                }
            }
        };
        let mut out = Vec::with_capacity(take_len);
        for _ in 0..take_len {
            if let Some(byte) = self.rx_queue.pop_front() {
                out.push(byte);
            }
        }
        Ok(out)
    }
}
