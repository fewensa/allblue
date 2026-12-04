#![forbid(unsafe_code)]

use allblue_core::{ChannelConfig, WriteMode};
use std::time::Duration;

/// Values 3 through 999 are reserved for future built-in profiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum BleProfile {
    #[default]
    Auto = 0,
    IvtFf00 = 1,
    FscUart = 2,
    Custom = 1000,
}

pub use allblue_core::{Uuid, WritePropertyMode};

#[derive(Clone, Debug)]
pub struct CustomProfile {
    pub service_uuid: Uuid,
    pub write_uuid: Uuid,
    pub notify_uuid: Option<Uuid>,
    pub flow_uuid: Option<Uuid>,
    pub write_property: WritePropertyMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BleServiceSelectionOrder {
    #[default]
    Auto,
    DeclarationOrder,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BleWriteRequest {
    pub characteristic_uuid: Option<Uuid>,
    pub with_response: Option<bool>,
    pub mode: WriteMode,
}

#[derive(Clone)]
pub struct BleEndpoint {
    pub device_id: String,
    pub profile: BleProfile,
    pub service_selection_order: BleServiceSelectionOrder,
    pub profile_candidates: Vec<crate::BleProfileCandidate>,
    pub preferred_mtu: Option<u16>,
    /// Restrict automatic characteristic selection to this service.
    pub service_uuid: Option<Uuid>,
    pub notify_uuid: Option<Uuid>,
    pub flow_uuid: Option<Uuid>,
    pub write_property: WritePropertyMode,
    pub custom_profile: Option<CustomProfile>,
    pub connect_timeout: Duration,
    pub channel: ChannelConfig,
}

impl BleEndpoint {
    pub fn with_preferred_mtu(mut self, mtu: u16) -> Self {
        self.preferred_mtu = Some(mtu);
        self
    }
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            profile: BleProfile::Auto,
            service_selection_order: BleServiceSelectionOrder::Auto,
            preferred_mtu: None,
            profile_candidates: Vec::new(),
            service_uuid: None,
            notify_uuid: None,
            flow_uuid: None,
            write_property: WritePropertyMode::Auto,
            custom_profile: None,
            connect_timeout: Duration::from_secs(10),
            channel: ChannelConfig {
                write_mode: WriteMode::Default,
                ..ChannelConfig::default()
            },
        }
    }
}

// BLE endpoint write controls refer to the channel configuration used on open.
impl std::ops::Deref for BleEndpoint {
    type Target = ChannelConfig;
    fn deref(&self) -> &ChannelConfig {
        &self.channel
    }
}
impl std::ops::DerefMut for BleEndpoint {
    fn deref_mut(&mut self) -> &mut ChannelConfig {
        &mut self.channel
    }
}
