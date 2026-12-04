use crate::{Error, ErrorCode, WriteMode};
use std::{fmt, str::FromStr};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedProfile {
    pub service_uuid: Uuid,
    pub write_uuid: Uuid,
    pub write_property: WritePropertyMode,
    pub notify_uuid: Option<Uuid>,
    pub flow_uuid: Option<Uuid>,
    pub write_mode: WriteMode,
}
