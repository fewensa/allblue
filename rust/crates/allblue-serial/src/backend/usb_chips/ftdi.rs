#![forbid(unsafe_code)]

use super::super::android_usb_serial::{UsbControl, UsbSerialChip};
use crate::{SerialEndpoint, SerialFlowControl, StopBits};
use allblue_core::{Error, ErrorCode, Result};

pub struct Ftdi {
    port: u16,
    indexed: bool,
    fast: bool,
    packet_size: usize,
}
impl Ftdi {
    pub fn new(interface: u8, pid: u16, revision: u16, packet_size: usize) -> Result<Self> {
        if packet_size < 2 {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid FTDI packet size",
            ));
        }
        Ok(Self {
            port: u16::from(interface) + 1,
            indexed: matches!(pid, 0x6010 | 0x6014),
            fast: pid == 0x6014 || (pid == 0x6010 && revision >= 0x0700),
            packet_size,
        })
    }

    fn baud(&self, rate: u32) -> Result<(u16, u16)> {
        let invalid = || Error::new(ErrorCode::InvalidArg, "Unrepresentable FTDI baud rate");
        if rate == 0 {
            return Err(invalid());
        }
        let mut best = None;
        for clock in [3_000_000u64, 12_000_000] {
            if clock == 12_000_000 && !self.fast {
                continue;
            }
            let rate = u64::from(rate);
            let nearest = (clock * 8 + rate / 2) / rate;
            for div in [8, 12, nearest.clamp(16, 0x1ffff)] {
                let error = (clock * 8).abs_diff(div * rate);
                if error * 100 > div * rate * 3 {
                    continue;
                }
                let ppm = error * 1_000_000 / (div * rate);
                if best.is_some_and(|(score, _, _)| score <= ppm) {
                    continue;
                }
                let frac = [0, 3, 2, 4, 1, 5, 6, 7][(div % 8) as usize];
                let encoded = match div {
                    8 => 0,
                    12 => 1,
                    _ => (div as u32 >> 3) | (frac << 14),
                };
                let high = (encoded >> 16) as u16 | if clock == 12_000_000 { 2 } else { 0 };
                let index = if self.indexed {
                    high << 8 | self.port
                } else {
                    high
                };
                best = Some((ppm, encoded as u16, index));
            }
        }
        best.map(|(_, v, i)| (v, i)).ok_or_else(invalid)
    }
}
impl UsbSerialChip for Ftdi {
    fn init_and_configure(&mut self, c: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()> {
        let (baud, index) = self.baud(cfg.baud_rate)?;
        let bits = cfg.data_bits as u16
            | (cfg.parity as u16) << 8
            | u16::from(cfg.stop_bits == StopBits::Two) << 12;
        let (mode, chars) = match cfg.flow_control {
            SerialFlowControl::None => (0, 0),
            SerialFlowControl::RtsCts => (1, 0),
            SerialFlowControl::XonXoff => (4, 0x1311),
        };
        c.transfer(0x40, 0, 0, self.port, &mut [])?;
        c.transfer(0x40, 4, bits, self.port, &mut [])?;
        c.transfer(0x40, 2, chars, mode << 8 | self.port, &mut [])?;
        c.transfer(0x40, 3, baud, index, &mut [])
    }
    fn set_dtr_rts(&mut self, c: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()> {
        c.transfer(
            0x40,
            1,
            0x0300 | u16::from(dtr) | (u16::from(rts) << 1),
            self.port,
            &mut [],
        )
    }
    fn decode_inbound(&mut self, urb: &[u8], out: &mut Vec<u8>) {
        for packet in urb.chunks(self.packet_size) {
            if let Some(payload) = packet.get(2..) {
                out.extend_from_slice(payload);
            }
        }
    }
}
