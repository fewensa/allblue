#![forbid(unsafe_code)]

use allblue_core::{ChannelConfig, Error, ErrorCode, Result};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const SPP_STANDARD_UUID: Uuid = Uuid::from_u128(0x00001101_0000_1000_8000_00805f9b34fb);

#[derive(Clone)]
pub struct ClassicEndpoint {
    pub device_id: String,
    pub rfcomm_channel: Option<u8>,
    pub spp_uuid: Uuid,
    pub mfi_protocol: Option<String>,
    pub secure: bool,
    pub connect_timeout: Duration,
    pub channel: ChannelConfig,
}

impl ClassicEndpoint {
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            rfcomm_channel: None,
            spp_uuid: SPP_STANDARD_UUID,
            mfi_protocol: None,
            secure: true,
            connect_timeout: Duration::from_secs(10),
            channel: ChannelConfig::default(),
        }
    }

    pub fn with_rfcomm_channel(mut self, channel: u8) -> Self {
        self.rfcomm_channel = Some(channel);
        self
    }

    pub fn direct_channel(&self) -> Result<Option<u8>> {
        match self.rfcomm_channel {
            None | Some(0) => Ok(None),
            Some(1..=30) if self.mfi_protocol.is_some() || self.spp_uuid != SPP_STANDARD_UUID => {
                Err(Error::new(
                    ErrorCode::InvalidArg,
                    "Direct RFCOMM channel conflicts with MFi protocol or custom service UUID",
                ))
            }
            Some(1..=30) => Ok(self.rfcomm_channel),
            _ => Err(Error::new(
                ErrorCode::InvalidArg,
                "RFCOMM channel exceeds 30",
            )),
        }
    }

    pub(crate) fn deadline(&self) -> Result<Instant> {
        Instant::now()
            .checked_add(self.connect_timeout)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Connection deadline out of range"))
    }
}

/// Parse the display order used in device IDs, most significant octet first.
pub fn parse_address(id: &str) -> Result<[u8; 6]> {
    let invalid = || Error::new(ErrorCode::InvalidArg, "Invalid Bluetooth device address");
    let id = if let Some(winrt) = id.strip_prefix("Bluetooth#") {
        winrt
            .rsplit_once('-')
            .map(|(_, remote)| remote)
            .filter(|remote| remote.len() == 17 && remote.as_bytes()[2] == b':')
            .ok_or_else(invalid)?
    } else {
        id
    };
    let bytes = id.as_bytes();
    let stride = match bytes.len() {
        12 => 2,
        17 if matches!(bytes[2], b':' | b'-') => 3,
        _ => return Err(invalid()),
    };
    let mut address = [0; 6];
    for (i, octet) in address.iter_mut().enumerate() {
        let start = i * stride;
        if stride == 3 && i > 0 && bytes[start - 1] != bytes[2] {
            return Err(invalid());
        }
        let hex = id.get(start..start + 2).ok_or_else(invalid)?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        *octet = u8::from_str_radix(hex, 16).map_err(|_| invalid())?;
    }
    Ok(address)
}
