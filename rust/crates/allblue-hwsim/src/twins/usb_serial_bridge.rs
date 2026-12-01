use crate::twins::faults::{TwinError, TwinResult};
use crate::twins::usb_proto::{
    UsbDeviceIdentity, UsbEndpointDesc, UsbInterfaceDesc, UsbSetupPacket, USB_TYPE_VENDOR,
};
use crate::twins::usb_serial_chips::{
    ModemLines, SerialCore, SerialLineCoding, SerialParity, SerialStopBits,
};
use std::collections::BTreeMap;

pub const CP210X_VID: u16 = 0x10C4;
pub const CP210X_PID: u16 = 0xEA60;

pub const CH340_VID: u16 = 0x1A86;
pub const CH340_PID: u16 = 0x7523;

/// Deterministic Silicon Labs CP210x (`0x10C4:0xEA60`) USB-Serial twin.
#[derive(Debug, Clone)]
pub struct Cp210xChipTwin {
    core: SerialCore,
    uart_enabled: bool,
    flow_config: [u8; 16],
}

impl Cp210xChipTwin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        let identity = UsbDeviceIdentity {
            vid: CP210X_VID,
            pid: CP210X_PID,
            bcd_device: 0x0100,
            device_class: 0x00,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 64,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualCP210x".to_string(),
            serial_number: serial_number.into(),
        };
        let interfaces = vec![UsbInterfaceDesc {
            interface_number: 0,
            alternate_setting: 0,
            class: 0xFF,
            subclass: 0x00,
            protocol: 0x00,
            endpoints: vec![
                UsbEndpointDesc::bulk_in(0x01, 64),
                UsbEndpointDesc::bulk_out(0x01, 64),
            ],
        }];
        Self {
            core: SerialCore::new(identity, interfaces),
            uart_enabled: false,
            flow_config: [0; 16],
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.core.identity
    }
    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.core.interfaces
    }
    pub const fn uart_enabled(&self) -> bool {
        self.uart_enabled
    }
    pub const fn line_coding(&self) -> SerialLineCoding {
        self.core.line_coding
    }
    pub const fn modem_lines(&self) -> ModemLines {
        self.core.modem
    }
    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.core.echo_enabled = enabled;
    }
    pub fn push_rx_bytes(&mut self, data: &[u8]) -> TwinResult<()> {
        self.core.push_rx(data)
    }
    pub fn inject_unplug(&mut self) {
        self.core.connected = false;
    }

    pub fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        data_out: &[u8],
    ) -> TwinResult<Vec<u8>> {
        if !self.core.connected {
            return Err(TwinError::Disconnected);
        }
        if let Some(res) = self.core.handle_standard(&setup) {
            return res;
        }
        if setup.request_type() != USB_TYPE_VENDOR {
            return Err(TwinError::Stalled);
        }
        match setup.b_request {
            0x00 => {
                self.uart_enabled = setup.w_value != 0;
                Ok(Vec::new())
            }
            0x03 => {
                self.core.line_coding.stop_bits = match setup.w_value & 0x000F {
                    0 => SerialStopBits::One,
                    1 => SerialStopBits::OnePointFive,
                    2 => SerialStopBits::Two,
                    _ => return Err(TwinError::Stalled),
                };
                self.core.line_coding.parity = match (setup.w_value >> 4) & 0x000F {
                    0 => SerialParity::None,
                    1 => SerialParity::Odd,
                    2 => SerialParity::Even,
                    3 => SerialParity::Mark,
                    4 => SerialParity::Space,
                    _ => return Err(TwinError::Stalled),
                };
                self.core.line_coding.data_bits = ((setup.w_value >> 8) & 0x000F) as u8;
                Ok(Vec::new())
            }
            0x07 => {
                if (setup.w_value & 0x0100) != 0 {
                    self.core.modem.dtr = (setup.w_value & 0x0001) != 0;
                }
                if (setup.w_value & 0x0200) != 0 {
                    self.core.modem.rts = (setup.w_value & 0x0002) != 0;
                }
                Ok(Vec::new())
            }
            0x12 => {
                if (setup.w_value & 0x05) != 0 {
                    self.core.tx_log.clear();
                }
                if (setup.w_value & 0x0A) != 0 {
                    self.core.rx_queue.clear();
                }
                Ok(Vec::new())
            }
            0x13 => {
                if data_out.len() < 16 {
                    return Err(TwinError::Stalled);
                }
                self.flow_config.copy_from_slice(&data_out[..16]);
                Ok(Vec::new())
            }
            0x1D => {
                let mut out = self.core.line_coding.baud_rate.to_le_bytes().to_vec();
                out.truncate(usize::from(setup.w_length));
                Ok(out)
            }
            0x1E => {
                let bytes: [u8; 4] = data_out
                    .get(..4)
                    .and_then(|s| s.try_into().ok())
                    .ok_or(TwinError::Stalled)?;
                self.core.line_coding.baud_rate = u32::from_le_bytes(bytes);
                Ok(Vec::new())
            }
            _ => Err(TwinError::Stalled),
        }
    }

    pub fn bulk_out(&mut self, data: &[u8]) -> TwinResult<usize> {
        self.core.write_out(data)
    }

    pub fn bulk_in(&mut self, max_len: usize) -> TwinResult<Vec<u8>> {
        self.core.read_raw(max_len)
    }
}

/// Deterministic WCH CH340 (`0x1A86:0x7523`) USB-Serial twin.
#[derive(Debug, Clone)]
pub struct Ch340ChipTwin {
    core: SerialCore,
    initialized: bool,
    registers: BTreeMap<u16, u16>,
}

impl Ch340ChipTwin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        let identity = UsbDeviceIdentity {
            vid: CH340_VID,
            pid: CH340_PID,
            bcd_device: 0x0264,
            device_class: 0xFF,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 8,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualCH340".to_string(),
            serial_number: serial_number.into(),
        };
        let interfaces = vec![UsbInterfaceDesc {
            interface_number: 0,
            alternate_setting: 0,
            class: 0xFF,
            subclass: 0x01,
            protocol: 0x02,
            endpoints: vec![
                UsbEndpointDesc::bulk_in(0x02, 32),
                UsbEndpointDesc::bulk_out(0x02, 32),
                UsbEndpointDesc::interrupt_in(0x01, 8, 1),
            ],
        }];
        Self {
            core: SerialCore::new(identity, interfaces),
            initialized: false,
            registers: BTreeMap::new(),
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.core.identity
    }
    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.core.interfaces
    }
    pub const fn is_initialized(&self) -> bool {
        self.initialized
    }
    pub const fn line_coding(&self) -> SerialLineCoding {
        self.core.line_coding
    }
    pub const fn modem_lines(&self) -> ModemLines {
        self.core.modem
    }
    pub fn register(&self, addr: u16) -> Option<u16> {
        self.registers.get(&addr).copied()
    }
    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.core.echo_enabled = enabled;
    }
    pub fn push_rx_bytes(&mut self, data: &[u8]) -> TwinResult<()> {
        self.core.push_rx(data)
    }
    pub fn inject_unplug(&mut self) {
        self.core.connected = false;
    }

    pub fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        _data_out: &[u8],
    ) -> TwinResult<Vec<u8>> {
        if !self.core.connected {
            return Err(TwinError::Disconnected);
        }
        if let Some(res) = self.core.handle_standard(&setup) {
            return res;
        }
        if setup.request_type() != USB_TYPE_VENDOR {
            return Err(TwinError::Stalled);
        }
        match setup.b_request {
            0x5F => {
                let mut reply = vec![0x31, 0x00];
                reply.truncate(usize::from(setup.w_length));
                Ok(reply)
            }
            0xA1 => {
                self.initialized = true;
                if setup.w_index != 0 {
                    self.apply_baud_reg(setup.w_index);
                }
                Ok(Vec::new())
            }
            0x9A => {
                self.registers.insert(setup.w_value, setup.w_index);
                if setup.w_value == 0x1312 {
                    self.apply_baud_reg(setup.w_index);
                } else if setup.w_value == 0x2518 {
                    self.apply_lcr(setup.w_index as u8);
                }
                Ok(Vec::new())
            }
            0x95 => {
                let val = self.registers.get(&setup.w_value).copied().unwrap_or(0);
                let mut reply = val.to_le_bytes().to_vec();
                reply.truncate(usize::from(setup.w_length));
                Ok(reply)
            }
            0xA4 => {
                self.core.modem.dtr = (setup.w_value & 0x20) == 0;
                self.core.modem.rts = (setup.w_value & 0x40) == 0;
                Ok(Vec::new())
            }
            _ => Err(TwinError::Stalled),
        }
    }

    fn apply_baud_reg(&mut self, reg: u16) {
        let prescaler = reg & 0x03;
        let divisor_hi = (reg >> 8) as u32;
        let denom = 256u32.saturating_sub(divisor_hi).max(1);
        let base_clock = match prescaler {
            0 => 48_000_000 / 512,
            1 => 48_000_000 / 64,
            2 => 48_000_000 / 8,
            _ => 48_000_000,
        };
        let baud = base_clock / denom;
        if baud > 0 {
            self.core.line_coding.baud_rate = baud;
        }
    }

    fn apply_lcr(&mut self, lcr: u8) {
        self.core.line_coding.data_bits = match lcr & 0x03 {
            0 => 5,
            1 => 6,
            2 => 7,
            _ => 8,
        };
        self.core.line_coding.stop_bits = if (lcr & 0x04) != 0 {
            SerialStopBits::Two
        } else {
            SerialStopBits::One
        };
        self.core.line_coding.parity = if (lcr & 0x08) == 0 {
            SerialParity::None
        } else {
            match (lcr >> 4) & 0x03 {
                0 => SerialParity::Odd,
                1 => SerialParity::Even,
                2 => SerialParity::Mark,
                _ => SerialParity::Space,
            }
        };
    }

    pub fn bulk_out(&mut self, data: &[u8]) -> TwinResult<usize> {
        self.core.write_out(data)
    }

    pub fn bulk_in(&mut self, max_len: usize) -> TwinResult<Vec<u8>> {
        self.core.read_raw(max_len)
    }
}
