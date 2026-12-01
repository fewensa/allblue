use crate::twins::ble_ivt_ff03::{GattNotification, CCCD_DISABLE, CCCD_NOTIFY_ENABLE};
use crate::twins::faults::{FragmentationPattern, TwinError, TwinResult};
use std::collections::VecDeque;

pub const FSC_SERVICE_UUID: &str = "49535343-fe7d-4ae5-8fa9-9fafd205e455";
pub const FSC_WRITE_UUID: &str = "49535343-8841-43f4-a8d4-ecbe34729bb3";
pub const FSC_NOTIFY_UUID: &str = "49535343-1e4d-4bd9-ba61-23c647249616";
pub const FSC_COMBINED_UUID: &str = "49535343-aca3-481c-91ec-d85e28a60318";

pub const CUSTOM_FLOW_SERVICE_UUID: &str = "a11b0000-1000-4000-8000-00805f9b34fb";
pub const CUSTOM_FLOW_NOTIFY_UUID: &str = "a11b0001-1000-4000-8000-00805f9b34fb";
pub const CUSTOM_FLOW_WRITE_UUID: &str = "a11b0002-1000-4000-8000-00805f9b34fb";
pub const CUSTOM_FLOW_CTRL_UUID: &str = "a11b0003-1000-4000-8000-00805f9b34fb";

pub const CUSTOM_FLOW_FRAME_MAGIC: u8 = 0xAA;
pub const BLE_PROFILE_FSC: i32 = 2;
pub const BLE_PROFILE_CUSTOM: i32 = 1000;
pub const WRITE_MODE_CUSTOM_FLOW: i32 = 1000;

/// Characteristic layout exposed by `FscUartTwin`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FscLayout {
    #[default]
    SplitTxRx,
    LegacyCombined,
}

/// Deterministic firmware twin for BLE FSC UART (`49535343-...`) with dynamic `ATT_MTU`.
#[derive(Debug, Clone)]
pub struct FscUartTwin {
    layout: FscLayout,
    connected: bool,
    att_mtu: u16,
    mtu_history: Vec<u16>,
    notify_enabled: bool,
    received_payload: Vec<u8>,
    notifications: VecDeque<GattNotification>,
    echo_enabled: bool,
    fragmentation: FragmentationPattern,
}

impl FscUartTwin {
    pub fn new(layout: FscLayout) -> Self {
        Self {
            layout,
            connected: true,
            att_mtu: 23,
            mtu_history: vec![23],
            notify_enabled: false,
            received_payload: Vec::new(),
            notifications: VecDeque::new(),
            echo_enabled: false,
            fragmentation: FragmentationPattern::None,
        }
    }

    pub const fn layout(&self) -> FscLayout {
        self.layout
    }

    pub const fn service_uuid(&self) -> &'static str {
        FSC_SERVICE_UUID
    }

    pub const fn write_uuid(&self) -> &'static str {
        match self.layout {
            FscLayout::SplitTxRx => FSC_WRITE_UUID,
            FscLayout::LegacyCombined => FSC_COMBINED_UUID,
        }
    }

    pub const fn notify_uuid(&self) -> &'static str {
        match self.layout {
            FscLayout::SplitTxRx => FSC_NOTIFY_UUID,
            FscLayout::LegacyCombined => FSC_COMBINED_UUID,
        }
    }

    pub fn characteristic_uuids(&self) -> Vec<&'static str> {
        match self.layout {
            FscLayout::SplitTxRx => vec![FSC_WRITE_UUID, FSC_NOTIFY_UUID],
            FscLayout::LegacyCombined => vec![FSC_COMBINED_UUID],
        }
    }

    pub const fn att_mtu(&self) -> u16 {
        self.att_mtu
    }

    pub const fn max_write_payload(&self) -> usize {
        (self.att_mtu as usize).saturating_sub(3)
    }

    pub fn mtu_history(&self) -> &[u16] {
        &self.mtu_history
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn received_payload(&self) -> &[u8] {
        &self.received_payload
    }

    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.echo_enabled = enabled;
    }

    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }

    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    /// Simulates an `ATT_MTU` exchange (for example `23 -> 247 -> 517`).
    pub fn negotiate_att_mtu(&mut self, new_mtu: u16) -> TwinResult<usize> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !(23..=517).contains(&new_mtu) {
            return Err(TwinError::InvalidArgument(format!(
                "ATT_MTU {new_mtu} out of valid BLE range 23..=517"
            )));
        }
        self.att_mtu = new_mtu;
        self.mtu_history.push(new_mtu);
        Ok(self.max_write_payload())
    }

    pub fn write_cccd(&mut self, characteristic_uuid: &str, value: [u8; 2]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !characteristic_uuid.eq_ignore_ascii_case(self.notify_uuid()) {
            return Err(TwinError::InvalidUuid(characteristic_uuid.to_string()));
        }
        self.notify_enabled = match value {
            CCCD_NOTIFY_ENABLE => true,
            CCCD_DISABLE => false,
            _ => {
                return Err(TwinError::InvalidArgument(format!(
                    "unsupported CCCD value: {:02X?}",
                    value
                )))
            }
        };
        Ok(())
    }

    pub fn write_characteristic(
        &mut self,
        characteristic_uuid: &str,
        data: &[u8],
    ) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !characteristic_uuid.eq_ignore_ascii_case(self.write_uuid()) {
            return Err(TwinError::InvalidUuid(characteristic_uuid.to_string()));
        }
        let max_len = self.max_write_payload();
        if data.len() > max_len {
            return Err(TwinError::PacketTooBig {
                len: data.len(),
                max: max_len,
            });
        }
        self.received_payload.extend_from_slice(data);
        if self.echo_enabled && self.notify_enabled {
            self.emit_notification(data)?;
        }
        Ok(())
    }

    pub fn emit_notification(&mut self, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !self.notify_enabled {
            return Ok(());
        }
        let uuid = self.notify_uuid();
        for chunk in self.fragmentation.split_chunks(payload) {
            self.notifications.push_back(GattNotification {
                characteristic_uuid: uuid,
                payload: chunk,
            });
        }
        Ok(())
    }

    pub fn drain_notifications(&mut self) -> Vec<GattNotification> {
        self.notifications.drain(..).collect()
    }
}

/// Encodes a custom flow-control frame `[0xAA, credit_delta, mtu_be_hi, mtu_be_lo]`.
pub const fn encode_custom_flow_frame(credit_delta: u8, mtu: u16) -> [u8; 4] {
    let bytes = mtu.to_be_bytes();
    [CUSTOM_FLOW_FRAME_MAGIC, credit_delta, bytes[0], bytes[1]]
}

/// Decodes a custom flow-control frame `[0xAA, credit_delta, mtu_be_hi, mtu_be_lo]`.
pub const fn decode_custom_flow_frame(packet: &[u8]) -> Option<(u8, u16)> {
    match packet {
        [CUSTOM_FLOW_FRAME_MAGIC, credit_delta, hi, lo, ..] => {
            Some((*credit_delta, u16::from_be_bytes([*hi, *lo])))
        }
        _ => None,
    }
}

/// Deterministic firmware twin exercising `BleProfile::Custom = 1000` and
/// `WriteMode::CustomFlow = 1000` with `[0xAA, credit_delta, mtu_be_hi, mtu_be_lo]` frames.
#[derive(Debug, Clone)]
pub struct CustomFlow1000Twin {
    connected: bool,
    flow_cccd_enabled: bool,
    notify_cccd_enabled: bool,
    cccd_order_violation: bool,
    initial_credits: u8,
    current_mtu: u16,
    peer_credits: u32,
    stall_remaining_ticks: u32,
    received_payload: Vec<u8>,
    notifications: VecDeque<GattNotification>,
    echo_enabled: bool,
    fragmentation: FragmentationPattern,
}

impl CustomFlow1000Twin {
    pub fn new(initial_credits: u8, initial_mtu: u16) -> Self {
        Self {
            connected: true,
            flow_cccd_enabled: false,
            notify_cccd_enabled: false,
            cccd_order_violation: false,
            initial_credits,
            current_mtu: initial_mtu.max(20),
            peer_credits: 0,
            stall_remaining_ticks: 0,
            received_payload: Vec::new(),
            notifications: VecDeque::new(),
            echo_enabled: false,
            fragmentation: FragmentationPattern::None,
        }
    }

    pub const fn profile_code(&self) -> i32 {
        BLE_PROFILE_CUSTOM
    }

    pub const fn write_mode_code(&self) -> i32 {
        WRITE_MODE_CUSTOM_FLOW
    }

    pub const fn service_uuid(&self) -> &'static str {
        CUSTOM_FLOW_SERVICE_UUID
    }

    pub const fn notify_uuid(&self) -> &'static str {
        CUSTOM_FLOW_NOTIFY_UUID
    }

    pub const fn write_uuid(&self) -> &'static str {
        CUSTOM_FLOW_WRITE_UUID
    }

    pub const fn flow_uuid(&self) -> &'static str {
        CUSTOM_FLOW_CTRL_UUID
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub const fn current_mtu(&self) -> u16 {
        self.current_mtu
    }

    pub const fn peer_credits(&self) -> u32 {
        self.peer_credits
    }

    pub const fn cccd_order_valid(&self) -> bool {
        !self.cccd_order_violation && self.flow_cccd_enabled
    }

    pub fn received_payload(&self) -> &[u8] {
        &self.received_payload
    }

    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.echo_enabled = enabled;
    }

    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }

    pub fn inject_credit_stall(&mut self, ticks: u32) {
        self.stall_remaining_ticks = self.stall_remaining_ticks.saturating_add(ticks);
    }

    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    pub fn write_cccd(&mut self, characteristic_uuid: &str, value: [u8; 2]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let enable = match value {
            CCCD_NOTIFY_ENABLE => true,
            CCCD_DISABLE => false,
            _ => {
                return Err(TwinError::InvalidArgument(format!(
                    "unsupported CCCD value: {:02X?}",
                    value
                )))
            }
        };
        if characteristic_uuid.eq_ignore_ascii_case(CUSTOM_FLOW_CTRL_UUID) {
            let was_enabled = self.flow_cccd_enabled;
            self.flow_cccd_enabled = enable;
            if enable && !was_enabled {
                if self.notify_cccd_enabled {
                    self.cccd_order_violation = true;
                }
                self.emit_flow_update(self.initial_credits, self.current_mtu)?;
            }
            Ok(())
        } else if characteristic_uuid.eq_ignore_ascii_case(CUSTOM_FLOW_NOTIFY_UUID) {
            let was_enabled = self.notify_cccd_enabled;
            self.notify_cccd_enabled = enable;
            if enable && !was_enabled && !self.flow_cccd_enabled {
                self.cccd_order_violation = true;
            }
            Ok(())
        } else {
            Err(TwinError::InvalidUuid(characteristic_uuid.to_string()))
        }
    }

    pub fn emit_flow_update(&mut self, credit_delta: u8, new_mtu: u16) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if new_mtu == 0 {
            return Err(TwinError::InvalidArgument("MTU must be non-zero".into()));
        }
        self.current_mtu = new_mtu;
        if self.flow_cccd_enabled {
            self.peer_credits = self.peer_credits.saturating_add(u32::from(credit_delta));
            self.notifications.push_back(GattNotification {
                characteristic_uuid: CUSTOM_FLOW_CTRL_UUID,
                payload: encode_custom_flow_frame(credit_delta, new_mtu).to_vec(),
            });
        }
        Ok(())
    }

    pub fn write_data(&mut self, data: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let max_len = usize::from(self.current_mtu);
        if data.len() > max_len {
            return Err(TwinError::PacketTooBig {
                len: data.len(),
                max: max_len,
            });
        }
        if self.peer_credits == 0 {
            return Err(TwinError::CreditExhausted);
        }
        self.peer_credits -= 1;
        self.received_payload.extend_from_slice(data);
        if self.echo_enabled && self.notify_cccd_enabled {
            self.emit_data_notification(data)?;
        }
        Ok(())
    }

    pub fn advance_tick(&mut self, replenish_credits: u8, next_mtu: Option<u16>) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if self.stall_remaining_ticks > 0 {
            self.stall_remaining_ticks -= 1;
            if self.stall_remaining_ticks == 0 {
                let mtu = next_mtu.unwrap_or(self.current_mtu);
                self.emit_flow_update(replenish_credits, mtu)?;
            }
        }
        Ok(())
    }

    pub fn emit_data_notification(&mut self, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !self.notify_cccd_enabled {
            return Ok(());
        }
        for chunk in self.fragmentation.split_chunks(payload) {
            self.notifications.push_back(GattNotification {
                characteristic_uuid: CUSTOM_FLOW_NOTIFY_UUID,
                payload: chunk,
            });
        }
        Ok(())
    }

    pub fn drain_notifications(&mut self) -> Vec<GattNotification> {
        self.notifications.drain(..).collect()
    }
}
