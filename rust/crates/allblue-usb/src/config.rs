#![forbid(unsafe_code)]

use allblue_core::{ChannelConfig, Error, ErrorCode, Result};
use std::time::Duration;

#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UsbBackend {
    #[default]
    Auto = 0,
    UsbPrint = 1,
    WinUsb = 2,
    Libusb = 3,
}

#[derive(Clone)]
pub struct UsbEndpoint {
    pub vid: u16,
    pub pid: u16,
    pub serial_number: Option<String>,
    pub interface_number: Option<u8>,
    pub in_endpoint: Option<u8>,
    pub out_endpoint: Option<u8>,
    pub backend: UsbBackend,
    pub android_fd: Option<i32>,
    pub open_timeout: Duration,
    pub channel: ChannelConfig,
}

impl UsbEndpoint {
    pub fn default_for(vid: u16, pid: u16) -> Self {
        Self {
            vid,
            pid,
            serial_number: None,
            interface_number: None,
            in_endpoint: None,
            out_endpoint: None,
            backend: UsbBackend::Auto,
            android_fd: None,
            open_timeout: Duration::from_secs(5),
            channel: ChannelConfig::default(),
        }
    }

    pub(crate) fn matches(&self, vid: u16, pid: u16, serial: Option<&str>) -> bool {
        self.vid == vid
            && self.pid == pid
            && self
                .serial_number
                .as_deref()
                .is_none_or(|s| Some(s) == serial)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self
            .in_endpoint
            .is_some_and(|n| !(0x81..=0x8f).contains(&n))
            || self.out_endpoint.is_some_and(|n| !(1..=15).contains(&n))
        {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid bulk endpoint address",
            ));
        }
        Ok(())
    }
}

/// One alternate setting. Only bulk endpoint addresses belong in this list.
#[derive(Clone, Debug)]
pub struct UsbInterface {
    pub number: u8,
    pub alternate: u8,
    pub class: u8,
    pub bulk_endpoints: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulkEndpoints {
    pub interface: u8,
    pub alternate: u8,
    pub input: Option<u8>,
    pub output: u8,
}

pub fn select_endpoints(
    endpoint: &UsbEndpoint,
    interfaces: impl IntoIterator<Item = UsbInterface>,
) -> Result<BulkEndpoints> {
    endpoint.validate()?;
    interfaces
        .into_iter()
        .filter_map(|iface| {
            if endpoint.interface_number.is_some_and(|n| n != iface.number) {
                return None;
            }
            let rank = match iface.class {
                0x07 => 0,
                0xff => 1,
                0x0a => 2,
                1 | 3 | 8 if endpoint.interface_number.is_none() => return None,
                _ => 3,
            };
            let find = |range: std::ops::RangeInclusive<u8>, requested: Option<u8>| {
                iface
                    .bulk_endpoints
                    .iter()
                    .copied()
                    .find(|ep| range.contains(ep) && requested.is_none_or(|n| n == *ep))
            };
            let output = find(1..=15, endpoint.out_endpoint)?;
            let input = find(0x81..=0x8f, endpoint.in_endpoint);
            if endpoint.in_endpoint.is_some() && input.is_none() {
                return None;
            }
            Some((
                (rank, iface.number, iface.alternate),
                BulkEndpoints {
                    interface: iface.number,
                    alternate: iface.alternate,
                    input,
                    output,
                },
            ))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, selected)| selected)
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching USB bulk interface"))
}
