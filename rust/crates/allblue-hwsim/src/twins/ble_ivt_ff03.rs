use crate::twins::faults::{
    build_manufacturer_mac_data, FragmentationPattern, MacByteOrder, TwinError, TwinResult,
};
use std::collections::VecDeque;

pub const IVT_SERVICE_UUID: &str = "0000ff00-0000-1000-8000-00805f9b34fb";
pub const IVT_NOTIFY_UUID: &str = "0000ff01-0000-1000-8000-00805f9b34fb";
pub const IVT_WRITE_UUID: &str = "0000ff02-0000-1000-8000-00805f9b34fb";
pub const IVT_FLOW_UUID: &str = "0000ff03-0000-1000-8000-00805f9b34fb";

pub const CCCD_DESCRIPTOR_UUID: u16 = 0x2902;
pub const CCCD_DISABLE: [u8; 2] = [0x00, 0x00];
pub const CCCD_NOTIFY_ENABLE: [u8; 2] = [0x01, 0x00];

pub const DEFAULT_IVT_MTU: u16 = 182;
pub const DEFAULT_IVT_INITIAL_CREDITS: u8 = 4;
pub const DEFAULT_COMPANY_ID: u16 = 0xFFFF;

pub const BLE_PROFILE_AUTO: i32 = 0;
pub const BLE_PROFILE_IVT_FF00: i32 = 1;
pub const WRITE_MODE_CHUNKED: i32 = 2;
pub const WRITE_MODE_IVT_FF03: i32 = 3;

/// Encodes an FF03 credit replenishment frame: `[0x01, credits]`.
pub const fn encode_ff03_credit(credits: u8) -> [u8; 2] {
    [0x01, credits]
}

/// Encodes an FF03 dynamic MTU frame: `[0x02, mtu_lo, mtu_hi]` (little-endian).
pub const fn encode_ff03_mtu(mtu: u16) -> [u8; 3] {
    let bytes = mtu.to_le_bytes();
    [0x02, bytes[0], bytes[1]]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleAdvertisement {
    pub local_name: String,
    pub service_uuids: Vec<&'static str>,
    pub company_id: u16,
    pub manufacturer_data: Vec<u8>,
    pub mac: [u8; 6],
    pub mac_order: MacByteOrder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GattNotification {
    pub characteristic_uuid: &'static str,
    pub payload: Vec<u8>,
}

/// Deterministic credit replenishment schedule for `IvtFf00WithFf03Twin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreditReplenishPolicy {
    Immediate {
        threshold: u8,
        grant: u8,
    },
    StallOnce {
        stall_after_packets: usize,
        stall_ticks: u32,
        post_stall_mtu: Option<u16>,
        post_stall_grant: u8,
        steady_grant: u8,
    },
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IvtFf03Config {
    pub local_name: String,
    pub mac: [u8; 6],
    pub mac_order: MacByteOrder,
    pub company_id: u16,
    pub initial_mtu: u16,
    pub initial_credits: u8,
    pub strict_cccd_order: bool,
    pub replenish: CreditReplenishPolicy,
}

impl Default for IvtFf03Config {
    fn default() -> Self {
        Self {
            local_name: "ALLBlue-IVT-FF03".to_string(),
            mac: [0xA1, 0x1B, 0x00, 0x00, 0xFF, 0x03],
            mac_order: MacByteOrder::BigEndian,
            company_id: DEFAULT_COMPANY_ID,
            initial_mtu: DEFAULT_IVT_MTU,
            initial_credits: DEFAULT_IVT_INITIAL_CREDITS,
            strict_cccd_order: false,
            replenish: CreditReplenishPolicy::Immediate {
                threshold: 0,
                grant: DEFAULT_IVT_INITIAL_CREDITS,
            },
        }
    }
}

/// Deterministic firmware twin for BLE Service `0xFF00` with `0xFF03` flow control.
#[derive(Debug, Clone)]
pub struct IvtFf00WithFf03Twin {
    config: IvtFf03Config,
    connected: bool,
    ff03_cccd_enabled: bool,
    ff01_cccd_enabled: bool,
    cccd_enable_history: Vec<&'static str>,
    cccd_order_violation: bool,
    current_mtu: u16,
    peer_credits: u32,
    packets_received: usize,
    received_payload: Vec<u8>,
    notifications: VecDeque<GattNotification>,
    query_rules: Vec<(Vec<u8>, Vec<u8>)>,
    echo_on_ff01: bool,
    fragmentation: FragmentationPattern,
    stall_triggered: bool,
    stall_remaining_ticks: u32,
    disconnect_after_packets: Option<usize>,
}

impl IvtFf00WithFf03Twin {
    pub fn new(config: IvtFf03Config) -> Self {
        let initial_mtu = config.initial_mtu.max(20);
        Self {
            config,
            connected: true,
            ff03_cccd_enabled: false,
            ff01_cccd_enabled: false,
            cccd_enable_history: Vec::new(),
            cccd_order_violation: false,
            current_mtu: initial_mtu,
            peer_credits: 0,
            packets_received: 0,
            received_payload: Vec::new(),
            notifications: VecDeque::new(),
            query_rules: Vec::new(),
            echo_on_ff01: false,
            fragmentation: FragmentationPattern::None,
            stall_triggered: false,
            stall_remaining_ticks: 0,
            disconnect_after_packets: None,
        }
    }

    pub fn advertisement(&self) -> BleAdvertisement {
        BleAdvertisement {
            local_name: self.config.local_name.clone(),
            service_uuids: vec![IVT_SERVICE_UUID],
            company_id: self.config.company_id,
            manufacturer_data: build_manufacturer_mac_data(
                self.config.company_id,
                self.config.mac,
                self.config.mac_order,
            ),
            mac: self.config.mac,
            mac_order: self.config.mac_order,
        }
    }

    pub fn characteristic_uuids(&self) -> [&'static str; 3] {
        [IVT_NOTIFY_UUID, IVT_WRITE_UUID, IVT_FLOW_UUID]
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
    pub const fn is_stalled(&self) -> bool {
        self.stall_remaining_ticks > 0
    }
    pub fn cccd_enable_history(&self) -> &[&'static str] {
        &self.cccd_enable_history
    }
    pub const fn cccd_order_valid(&self) -> bool {
        !self.cccd_order_violation && self.ff03_cccd_enabled
    }
    pub const fn cccd_race_detected(&self) -> bool {
        self.cccd_order_violation
    }
    pub fn received_payload(&self) -> &[u8] {
        &self.received_payload
    }
    pub const fn packets_received(&self) -> usize {
        self.packets_received
    }
    pub fn set_echo_on_ff01(&mut self, enabled: bool) {
        self.echo_on_ff01 = enabled;
    }
    pub fn register_query_response(&mut self, query: Vec<u8>, response: Vec<u8>) {
        self.query_rules.push((query, response));
    }
    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }
    pub fn set_disconnect_after_packets(&mut self, count: Option<usize>) {
        self.disconnect_after_packets = count;
    }
    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }
    pub fn inject_credit_stall(&mut self, ticks: u32) {
        self.stall_remaining_ticks = self.stall_remaining_ticks.saturating_add(ticks);
    }

    /// Handles a write to the `0x2902` CCCD descriptor of `FF03` or `FF01`.
    pub fn write_cccd(&mut self, characteristic_uuid: &str, value: [u8; 2]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let enable = parse_cccd_value(value)?;
        if characteristic_uuid.eq_ignore_ascii_case(IVT_FLOW_UUID) {
            let was_enabled = self.ff03_cccd_enabled;
            self.ff03_cccd_enabled = enable;
            if enable && !was_enabled {
                self.cccd_enable_history.push(IVT_FLOW_UUID);
                if self.ff01_cccd_enabled {
                    self.cccd_order_violation = true;
                    if self.config.strict_cccd_order {
                        return Err(TwinError::CccdOrderViolation {
                            expected: IVT_FLOW_UUID,
                            got: IVT_NOTIFY_UUID,
                        });
                    }
                }
                self.emit_initial_flow_burst();
            }
            Ok(())
        } else if characteristic_uuid.eq_ignore_ascii_case(IVT_NOTIFY_UUID) {
            let was_enabled = self.ff01_cccd_enabled;
            self.ff01_cccd_enabled = enable;
            if enable && !was_enabled {
                self.cccd_enable_history.push(IVT_NOTIFY_UUID);
                if !self.ff03_cccd_enabled {
                    self.cccd_order_violation = true;
                    if self.config.strict_cccd_order {
                        return Err(TwinError::CccdOrderViolation {
                            expected: IVT_FLOW_UUID,
                            got: IVT_NOTIFY_UUID,
                        });
                    }
                }
            }
            Ok(())
        } else {
            Err(TwinError::InvalidUuid(characteristic_uuid.to_string()))
        }
    }

    fn emit_initial_flow_burst(&mut self) {
        self.notifications.push_back(GattNotification {
            characteristic_uuid: IVT_FLOW_UUID,
            payload: encode_ff03_mtu(self.current_mtu).to_vec(),
        });
        if self.config.initial_credits > 0 {
            self.peer_credits = self
                .peer_credits
                .saturating_add(u32::from(self.config.initial_credits));
            self.notifications.push_back(GattNotification {
                characteristic_uuid: IVT_FLOW_UUID,
                payload: encode_ff03_credit(self.config.initial_credits).to_vec(),
            });
        }
    }

    /// Handles an outbound GATT write to `0xFF02`.
    pub fn write_ff02(&mut self, data: &[u8]) -> TwinResult<()> {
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
        self.packets_received += 1;
        self.received_payload.extend_from_slice(data);

        if let Some(limit) = self.disconnect_after_packets {
            if self.packets_received >= limit {
                self.connected = false;
                return Err(TwinError::Disconnected);
            }
        }
        if let Some((_, response)) = self
            .query_rules
            .iter()
            .find(|(query, _)| query.as_slice() == data)
            .cloned()
        {
            self.emit_ff01_notification(&response)?;
        } else if self.echo_on_ff01 && self.ff01_cccd_enabled {
            self.emit_ff01_notification(data)?;
        }
        self.maybe_auto_replenish();
        Ok(())
    }

    fn maybe_auto_replenish(&mut self) {
        if self.stall_remaining_ticks > 0 {
            return;
        }
        match self.config.replenish.clone() {
            CreditReplenishPolicy::Immediate { threshold, grant } => {
                if self.peer_credits <= u32::from(threshold) && grant > 0 {
                    let _ = self.grant_credits(grant);
                }
            }
            CreditReplenishPolicy::StallOnce {
                stall_after_packets,
                stall_ticks,
                steady_grant,
                ..
            } => {
                if !self.stall_triggered && self.packets_received >= stall_after_packets {
                    self.stall_triggered = true;
                    self.stall_remaining_ticks = stall_ticks;
                } else if self.stall_triggered && self.peer_credits == 0 && steady_grant > 0 {
                    let _ = self.grant_credits(steady_grant);
                }
            }
            CreditReplenishPolicy::Manual => {}
        }
    }

    pub fn advance_tick(&mut self) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if self.stall_remaining_ticks == 0 {
            return Ok(());
        }
        self.stall_remaining_ticks -= 1;
        if self.stall_remaining_ticks == 0 {
            if let CreditReplenishPolicy::StallOnce {
                post_stall_mtu,
                post_stall_grant,
                ..
            } = self.config.replenish.clone()
            {
                if let Some(new_mtu) = post_stall_mtu {
                    self.update_mtu(new_mtu)?;
                }
                if post_stall_grant > 0 {
                    self.grant_credits(post_stall_grant)?;
                }
            }
        }
        Ok(())
    }

    pub fn grant_credits(&mut self, credits: u8) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if self.ff03_cccd_enabled {
            self.peer_credits = self.peer_credits.saturating_add(u32::from(credits));
            self.notifications.push_back(GattNotification {
                characteristic_uuid: IVT_FLOW_UUID,
                payload: encode_ff03_credit(credits).to_vec(),
            });
        }
        Ok(())
    }

    pub fn update_mtu(&mut self, mtu: u16) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if mtu == 0 {
            return Err(TwinError::InvalidArgument("MTU must be non-zero".into()));
        }
        self.current_mtu = mtu;
        if self.ff03_cccd_enabled {
            self.notifications.push_back(GattNotification {
                characteristic_uuid: IVT_FLOW_UUID,
                payload: encode_ff03_mtu(mtu).to_vec(),
            });
        }
        Ok(())
    }

    pub fn emit_ff01_notification(&mut self, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if self.ff01_cccd_enabled {
            for chunk in self.fragmentation.split_chunks(payload) {
                self.notifications.push_back(GattNotification {
                    characteristic_uuid: IVT_NOTIFY_UUID,
                    payload: chunk,
                });
            }
        }
        Ok(())
    }

    pub fn drain_notifications(&mut self) -> Vec<GattNotification> {
        self.notifications.drain(..).collect()
    }
}

/// Deterministic firmware twin for BLE Service `0xFF00` WITHOUT `0xFF03`.
///
/// Verifies `WriteMode::Chunked` fallback when `0xFF03` is absent.
#[derive(Debug, Clone)]
pub struct IvtFf00NoFf03Twin {
    local_name: String,
    mac: [u8; 6],
    mac_order: MacByteOrder,
    company_id: u16,
    connected: bool,
    att_mtu: u16,
    ff01_cccd_enabled: bool,
    received_payload: Vec<u8>,
    notifications: VecDeque<GattNotification>,
    echo_on_ff01: bool,
    fragmentation: FragmentationPattern,
}

impl IvtFf00NoFf03Twin {
    pub fn new(
        local_name: impl Into<String>,
        mac: [u8; 6],
        mac_order: MacByteOrder,
        att_mtu: u16,
    ) -> Self {
        Self {
            local_name: local_name.into(),
            mac,
            mac_order,
            company_id: DEFAULT_COMPANY_ID,
            connected: true,
            att_mtu: att_mtu.clamp(23, 517),
            ff01_cccd_enabled: false,
            received_payload: Vec::new(),
            notifications: VecDeque::new(),
            echo_on_ff01: false,
            fragmentation: FragmentationPattern::None,
        }
    }

    pub fn advertisement(&self) -> BleAdvertisement {
        BleAdvertisement {
            local_name: self.local_name.clone(),
            service_uuids: vec![IVT_SERVICE_UUID],
            company_id: self.company_id,
            manufacturer_data: build_manufacturer_mac_data(
                self.company_id,
                self.mac,
                self.mac_order,
            ),
            mac: self.mac,
            mac_order: self.mac_order,
        }
    }

    pub const fn has_ff03(&self) -> bool {
        false
    }
    pub fn characteristic_uuids(&self) -> [&'static str; 2] {
        [IVT_NOTIFY_UUID, IVT_WRITE_UUID]
    }
    pub const fn expected_fallback_write_mode(&self) -> i32 {
        WRITE_MODE_CHUNKED
    }
    pub const fn att_mtu(&self) -> u16 {
        self.att_mtu
    }
    pub const fn max_write_payload(&self) -> usize {
        (self.att_mtu as usize).saturating_sub(3)
    }
    pub const fn is_connected(&self) -> bool {
        self.connected
    }
    pub fn received_payload(&self) -> &[u8] {
        &self.received_payload
    }
    pub fn set_echo_on_ff01(&mut self, enabled: bool) {
        self.echo_on_ff01 = enabled;
    }
    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }
    pub fn inject_disconnect(&mut self) {
        self.connected = false;
    }

    pub fn set_att_mtu(&mut self, att_mtu: u16) -> TwinResult<()> {
        if !(23..=517).contains(&att_mtu) {
            return Err(TwinError::InvalidArgument(format!(
                "ATT_MTU {att_mtu} out of range 23..=517"
            )));
        }
        self.att_mtu = att_mtu;
        Ok(())
    }

    pub fn write_cccd(&mut self, characteristic_uuid: &str, value: [u8; 2]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !characteristic_uuid.eq_ignore_ascii_case(IVT_NOTIFY_UUID) {
            return Err(TwinError::InvalidUuid(characteristic_uuid.to_string()));
        }
        self.ff01_cccd_enabled = parse_cccd_value(value)?;
        Ok(())
    }

    pub fn write_ff02(&mut self, data: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        let max_len = self.max_write_payload();
        if data.len() > max_len {
            return Err(TwinError::PacketTooBig {
                len: data.len(),
                max: max_len,
            });
        }
        self.received_payload.extend_from_slice(data);
        if self.echo_on_ff01 && self.ff01_cccd_enabled {
            self.emit_ff01_notification(data)?;
        }
        Ok(())
    }

    pub fn emit_ff01_notification(&mut self, payload: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if self.ff01_cccd_enabled {
            for chunk in self.fragmentation.split_chunks(payload) {
                self.notifications.push_back(GattNotification {
                    characteristic_uuid: IVT_NOTIFY_UUID,
                    payload: chunk,
                });
            }
        }
        Ok(())
    }

    pub fn drain_notifications(&mut self) -> Vec<GattNotification> {
        self.notifications.drain(..).collect()
    }
}

fn parse_cccd_value(value: [u8; 2]) -> TwinResult<bool> {
    match value {
        CCCD_NOTIFY_ENABLE => Ok(true),
        CCCD_DISABLE => Ok(false),
        _ => Err(TwinError::InvalidArgument(format!(
            "unsupported CCCD value: {:02X?}",
            value
        ))),
    }
}
