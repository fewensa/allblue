#![forbid(unsafe_code)]

use super::super::android_usb_serial::{UsbControl, UsbSerialChip};
use crate::{SerialEndpoint, SerialFlowControl, StopBits};
use allblue_core::Result;

pub struct Cp210x(pub u8);
impl UsbSerialChip for Cp210x {
    fn init_and_configure(&mut self, c: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()> {
        let interface = u16::from(self.0);
        let line = (cfg.data_bits as u16) << 8
            | (cfg.parity as u16) << 4
            | (u16::from(cfg.stop_bits == StopBits::Two) * 2);
        c.transfer(0x41, 0, 1, interface, &mut [])?;
        c.transfer(0x41, 0x1e, 0, interface, &mut cfg.baud_rate.to_le_bytes())?;
        c.transfer(0x41, 3, line, interface, &mut [])?;
        // Four little-endian words: handshake, replacement, XON limit, XOFF limit.
        let mut flow = [0; 16];
        flow[0] = 1;
        flow[4] = 0x40;
        match cfg.flow_control {
            SerialFlowControl::RtsCts => {
                flow[0] |= 8;
                flow[4] = 0x80;
            }
            SerialFlowControl::XonXoff => {
                flow[4] |= 3;
                flow[8] = 16;
                flow[12] = 16;
            }
            SerialFlowControl::None => {}
        }
        c.transfer(0x41, 0x13, 0, interface, &mut flow)
    }
    fn set_dtr_rts(&mut self, c: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()> {
        c.transfer(
            0x41,
            7,
            0x0300 | u16::from(dtr) | (u16::from(rts) << 1),
            u16::from(self.0),
            &mut [],
        )
    }
}
