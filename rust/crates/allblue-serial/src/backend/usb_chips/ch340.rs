#![forbid(unsafe_code)]

use super::super::android_usb_serial::{UsbControl, UsbSerialChip};
use crate::{Parity, SerialEndpoint, SerialFlowControl, StopBits};
use allblue_core::{Error, ErrorCode, Result};

pub struct Ch340;

fn baud_registers(rate: u32, version: u8) -> Result<(u16, u16)> {
    let rate = u64::from(rate);
    if rate != 0 {
        // The 48 MHz oscillator is divided by 8, 64, 512 or 4096,
        // followed by an 8-bit reload counter.
        for prescaler in (0..=3).rev() {
            let scale = 1u64 << (12 - 3 * prescaler);
            let unit = rate * scale;
            // Older revisions expose the fractional reload in a separate register.
            let precision = if version < 0x30 { 256 } else { 1 };
            let divisor = (48_000_000 * precision + unit / 2) / unit;
            if (2 * precision..=256 * precision).contains(&divisor)
                && (unit * divisor).abs_diff(48_000_000 * precision) * 100
                    <= 48_000_000 * precision * 3
            {
                let reload = ((256 * precision - divisor) * (256 / precision)) as u16;
                let mode = if version < 0x30 { 0 } else { 0x80 };
                return Ok((reload & 0xff00 | mode | prescaler, reload & 0xff));
            }
        }
    }
    Err(Error::new(
        ErrorCode::InvalidArg,
        "Unrepresentable CH340 baud rate",
    ))
}
impl UsbSerialChip for Ch340 {
    fn init_and_configure(&mut self, c: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()> {
        if cfg.flow_control == SerialFlowControl::XonXoff {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "CH340 software flow control unavailable",
            ));
        }
        let lcr = 0xc0
            | (cfg.data_bits as u16 - 5)
            | u16::from(cfg.stop_bits == StopBits::Two) << 2
            | match cfg.parity {
                Parity::None => 0,
                Parity::Odd => 8,
                Parity::Even => 0x18,
            };
        let mut version = [0; 2];
        c.transfer(0xc0, 0x5f, 0, 0, &mut version)?;
        let (baud, fraction) = baud_registers(cfg.baud_rate, version[0])?;
        c.transfer(0x40, 0xa1, 0, 0, &mut [])?;
        c.transfer(0x40, 0x9a, 0x1312, baud, &mut [])?;
        c.transfer(0x40, 0x9a, 0x0f2c, fraction, &mut [])?;
        c.transfer(0x40, 0x9a, 0x2518, lcr, &mut [])?;
        c.transfer(
            0x40,
            0x9a,
            0x2727,
            if cfg.flow_control == SerialFlowControl::RtsCts {
                0x0101
            } else {
                0
            },
            &mut [],
        )
    }
    fn set_dtr_rts(&mut self, c: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()> {
        c.transfer(
            0x40,
            0xa4,
            !((u16::from(dtr) << 5) | (u16::from(rts) << 6)),
            0,
            &mut [],
        )
    }
}
