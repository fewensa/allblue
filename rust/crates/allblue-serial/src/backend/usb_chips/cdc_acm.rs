#![forbid(unsafe_code)]

use super::super::android_usb_serial::{UsbControl, UsbSerialChip};
use crate::{SerialEndpoint, SerialFlowControl, StopBits};
use allblue_core::{Error, ErrorCode, Result};

pub struct CdcAcm(pub u8);
impl UsbSerialChip for CdcAcm {
    fn init_and_configure(&mut self, c: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()> {
        if cfg.flow_control != SerialFlowControl::None {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "CDC ACM has no standard flow control request",
            ));
        }
        let mut coding = [0; 7];
        coding[..4].copy_from_slice(&cfg.baud_rate.to_le_bytes());
        coding[4] = u8::from(cfg.stop_bits == StopBits::Two) * 2;
        coding[5] = cfg.parity as u8;
        coding[6] = cfg.data_bits as u8;
        c.transfer(0x21, 0x20, 0, u16::from(self.0), &mut coding)
    }
    fn set_dtr_rts(&mut self, c: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()> {
        c.transfer(
            0x21,
            0x22,
            u16::from(dtr) | (u16::from(rts) << 1),
            u16::from(self.0),
            &mut [],
        )
    }
}
