#![forbid(unsafe_code)]

use allblue_core::{ChannelConfig, Error, ErrorCode, WriteMode};
use std::{fmt, str::FromStr, time::Duration};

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

/// A normalized Bluetooth UUID, including assigned 16-bit and 32-bit numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub u128);

impl Uuid {
    pub const fn assigned(number: u32) -> Self {
        Self(((number as u128) << 96) | 0x0000_1000_8000_0080_5f9b_34fb)
    }
}

impl FromStr for Uuid {
    type Err = Error;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let invalid = || Error::new(ErrorCode::InvalidArg, "Invalid Bluetooth UUID");
        if matches!(input.len(), 4 | 8) && input.bytes().all(|b| b.is_ascii_hexdigit()) {
            return u32::from_str_radix(input, 16)
                .map(Self::assigned)
                .map_err(|_| invalid());
        }
        if input.len() != 36 {
            return Err(invalid());
        }
        let mut value = 0u128;
        for (i, b) in input.bytes().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if b != b'-' {
                    return Err(invalid());
                }
            } else {
                let digit = char::from(b).to_digit(16).ok_or_else(invalid)?;
                value = (value << 4) | u128::from(digit);
            }
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            n >> 96,
            (n >> 80) as u16,
            (n >> 64) as u16,
            (n >> 48) as u16,
            n & 0xffff_ffff_ffff
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WritePropertyMode {
    #[default]
    Auto,
    WithoutResponse,
    WithResponse,
}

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
