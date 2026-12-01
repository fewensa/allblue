use crate::twins::faults::{NakInjector, TwinError, TwinResult};
use crate::twins::usb_proto::{
    handle_standard_get_descriptor, UsbDeviceIdentity, UsbEndpointDesc, UsbInterfaceDesc,
    UsbSetupPacket, USB_REQ_SET_CONFIGURATION, USB_TYPE_CLASS, USB_TYPE_STANDARD, USB_TYPE_VENDOR,
};
use std::collections::VecDeque;

pub use crate::twins::usb_serial_bridge::{
    Ch340ChipTwin, Cp210xChipTwin, CH340_PID, CH340_VID, CP210X_PID, CP210X_VID,
};

pub const FTDI_VID: u16 = 0x0403;
pub const FTDI_PID_FT232R: u16 = 0x6001;
pub const FTDI_DEFAULT_MODEM_STATUS: [u8; 2] = [0x01, 0x60];
pub const FTDI_FS_PACKET_SIZE: usize = 64;
pub const FTDI_HS_PACKET_SIZE: usize = 512;

pub const CDC_ACM_VID: u16 = 0x1209;
pub const CDC_ACM_PID: u16 = 0xA11C;
pub const USB_CLASS_CDC_COMM: u8 = 0x02;
pub const USB_SUBCLASS_ACM: u8 = 0x02;
pub const USB_CLASS_CDC_DATA: u8 = 0x0A;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SerialParity {
    #[default]
    None,
    Odd,
    Even,
    Mark,
    Space,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SerialStopBits {
    #[default]
    One,
    OnePointFive,
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerialLineCoding {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: SerialParity,
    pub stop_bits: SerialStopBits,
}

impl Default for SerialLineCoding {
    fn default() -> Self {
        Self {
            baud_rate: 115_200,
            data_bits: 8,
            parity: SerialParity::None,
            stop_bits: SerialStopBits::One,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ModemLines {
    pub dtr: bool,
    pub rts: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SerialCore {
    pub identity: UsbDeviceIdentity,
    pub interfaces: Vec<UsbInterfaceDesc>,
    pub connected: bool,
    pub line_coding: SerialLineCoding,
    pub modem: ModemLines,
    pub echo_enabled: bool,
    pub tx_log: Vec<u8>,
    pub rx_queue: VecDeque<u8>,
    pub nak_out: NakInjector,
    pub nak_in: NakInjector,
}

impl SerialCore {
    pub(crate) fn new(identity: UsbDeviceIdentity, interfaces: Vec<UsbInterfaceDesc>) -> Self {
        Self {
            identity,
            interfaces,
            connected: true,
            line_coding: SerialLineCoding::default(),
            modem: ModemLines::default(),
            echo_enabled: true,
            tx_log: Vec::new(),
            rx_queue: VecDeque::new(),
            nak_out: NakInjector::default(),
            nak_in: NakInjector::default(),
        }
    }

    pub(crate) fn handle_standard(&self, setup: &UsbSetupPacket) -> Option<TwinResult<Vec<u8>>> {
        if let Some(desc) = handle_standard_get_descriptor(setup, &self.identity, &self.interfaces)
        {
            return Some(Ok(desc));
        }
        if setup.request_type() == USB_TYPE_STANDARD && setup.b_request == USB_REQ_SET_CONFIGURATION
        {
            return Some(Ok(Vec::new()));
        }
        None
    }

    pub(crate) fn write_out(&mut self, data: &[u8]) -> TwinResult<usize> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.nak_out.check()?;
        self.tx_log.extend_from_slice(data);
        if self.echo_enabled {
            self.rx_queue.extend(data.iter().copied());
        }
        Ok(data.len())
    }

    pub(crate) fn read_raw(&mut self, max_len: usize) -> TwinResult<Vec<u8>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.nak_in.check()?;
        let take = self.rx_queue.len().min(max_len);
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(b) = self.rx_queue.pop_front() {
                out.push(b);
            }
        }
        Ok(out)
    }

    pub(crate) fn push_rx(&mut self, data: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.rx_queue.extend(data.iter().copied());
        Ok(())
    }
}

/// Deterministic FTDI USB-Serial twin injecting authentic 2-byte `[0x01, 0x60]`
/// modem-status headers at the start of every 64 B (FS) or 512 B (HS) Bulk IN packet.
#[derive(Debug, Clone)]
pub struct FtdiChipTwin {
    core: SerialCore,
    packet_size: usize,
    modem_status: [u8; 2],
    latency_timer_ms: u8,
    flow_control: u8,
}

impl FtdiChipTwin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        Self::with_packet_size(serial_number, FTDI_FS_PACKET_SIZE)
    }

    pub fn new_high_speed(serial_number: impl Into<String>) -> Self {
        Self::with_packet_size(serial_number, FTDI_HS_PACKET_SIZE)
    }

    fn with_packet_size(serial_number: impl Into<String>, packet_size: usize) -> Self {
        let mps = packet_size as u16;
        let identity = UsbDeviceIdentity {
            vid: FTDI_VID,
            pid: FTDI_PID_FT232R,
            bcd_device: 0x0600,
            device_class: 0x00,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 64,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualFTDI".to_string(),
            serial_number: serial_number.into(),
        };
        let interfaces = vec![UsbInterfaceDesc {
            interface_number: 0,
            alternate_setting: 0,
            class: 0xFF,
            subclass: 0xFF,
            protocol: 0xFF,
            endpoints: vec![
                UsbEndpointDesc::bulk_in(0x01, mps),
                UsbEndpointDesc::bulk_out(0x02, mps),
            ],
        }];
        Self {
            core: SerialCore::new(identity, interfaces),
            packet_size,
            modem_status: FTDI_DEFAULT_MODEM_STATUS,
            latency_timer_ms: 16,
            flow_control: 0,
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.core.identity
    }
    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.core.interfaces
    }
    pub const fn packet_size(&self) -> usize {
        self.packet_size
    }
    pub const fn modem_status(&self) -> [u8; 2] {
        self.modem_status
    }
    pub const fn line_coding(&self) -> SerialLineCoding {
        self.core.line_coding
    }
    pub const fn modem_lines(&self) -> ModemLines {
        self.core.modem
    }
    pub const fn latency_timer_ms(&self) -> u8 {
        self.latency_timer_ms
    }
    pub const fn flow_control(&self) -> u8 {
        self.flow_control
    }
    pub fn tx_log(&self) -> &[u8] {
        &self.core.tx_log
    }
    pub fn set_modem_status(&mut self, status: [u8; 2]) {
        self.modem_status = status;
    }
    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.core.echo_enabled = enabled;
    }
    pub fn push_rx_bytes(&mut self, data: &[u8]) -> TwinResult<()> {
        self.core.push_rx(data)
    }
    pub fn inject_nak_out(&mut self, count: usize) {
        self.core.nak_out.enqueue(count);
    }
    pub fn inject_nak_in(&mut self, count: usize) {
        self.core.nak_in.enqueue(count);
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
            0x00 => match setup.w_value {
                0 => {
                    self.core.rx_queue.clear();
                    self.core.tx_log.clear();
                    Ok(Vec::new())
                }
                1 => {
                    self.core.rx_queue.clear();
                    Ok(Vec::new())
                }
                2 => {
                    self.core.tx_log.clear();
                    Ok(Vec::new())
                }
                _ => Err(TwinError::Stalled),
            },
            0x01 => {
                if (setup.w_value & 0x0100) != 0 {
                    self.core.modem.dtr = (setup.w_value & 0x0001) != 0;
                }
                if (setup.w_value & 0x0200) != 0 {
                    self.core.modem.rts = (setup.w_value & 0x0002) != 0;
                }
                Ok(Vec::new())
            }
            0x02 => {
                self.flow_control = (setup.w_index >> 8) as u8;
                Ok(Vec::new())
            }
            0x03 => {
                self.core.line_coding.baud_rate = decode_ftdi_baud(setup.w_value, setup.w_index);
                Ok(Vec::new())
            }
            0x04 => {
                self.core.line_coding.data_bits = (setup.w_value & 0x00FF) as u8;
                self.core.line_coding.parity = match (setup.w_value >> 8) & 0x07 {
                    0 => SerialParity::None,
                    1 => SerialParity::Odd,
                    2 => SerialParity::Even,
                    3 => SerialParity::Mark,
                    4 => SerialParity::Space,
                    _ => return Err(TwinError::Stalled),
                };
                self.core.line_coding.stop_bits = match (setup.w_value >> 11) & 0x03 {
                    0 => SerialStopBits::One,
                    1 => SerialStopBits::OnePointFive,
                    2 => SerialStopBits::Two,
                    _ => return Err(TwinError::Stalled),
                };
                Ok(Vec::new())
            }
            0x05 => {
                let mut reply = self.modem_status.to_vec();
                reply.truncate(usize::from(setup.w_length));
                Ok(reply)
            }
            0x09 => {
                self.latency_timer_ms = (setup.w_value & 0xFF) as u8;
                Ok(Vec::new())
            }
            _ => Err(TwinError::Stalled),
        }
    }

    pub fn bulk_out(&mut self, data: &[u8]) -> TwinResult<usize> {
        self.core.write_out(data)
    }

    /// Emits a single FTDI Bulk IN packet prefixed with the 2-byte `[0x01, 0x60]` header.
    pub fn bulk_in_packet(&mut self) -> TwinResult<Vec<u8>> {
        if !self.core.connected {
            return Err(TwinError::Disconnected);
        }
        self.core.nak_in.check()?;
        let max_payload = self.packet_size.saturating_sub(2);
        let take = self.core.rx_queue.len().min(max_payload);
        let mut packet = Vec::with_capacity(2 + take);
        packet.extend_from_slice(&self.modem_status);
        for _ in 0..take {
            if let Some(byte) = self.core.rx_queue.pop_front() {
                packet.push(byte);
            }
        }
        Ok(packet)
    }

    /// Drains all queued RX bytes into consecutive 64 B / 512 B FTDI Bulk IN packets.
    pub fn drain_bulk_in_packets(&mut self) -> TwinResult<Vec<Vec<u8>>> {
        if !self.core.connected {
            return Err(TwinError::Disconnected);
        }
        let mut packets = Vec::new();
        while !self.core.rx_queue.is_empty() {
            packets.push(self.bulk_in_packet()?);
        }
        Ok(packets)
    }
}

fn decode_ftdi_baud(w_value: u16, w_index: u16) -> u32 {
    let base_div = u32::from(w_value & 0x3FFF);
    if base_div == 0 {
        return 3_000_000;
    }
    if base_div == 1 && (w_value & 0xC000) == 0 && (w_index & 1) == 0 {
        return 2_000_000;
    }
    let frac_code = (((w_index & 1) << 2) | ((w_value >> 14) & 0x03)) as usize;
    const SUB_EIGHTHS: [u32; 8] = [0, 4, 2, 1, 3, 5, 6, 7];
    let eighths = base_div
        .saturating_mul(8)
        .saturating_add(SUB_EIGHTHS[frac_code]);
    if eighths == 0 {
        return 3_000_000;
    }
    (24_000_000 + (eighths / 2)) / eighths
}

/// Deterministic USB CDC-ACM (Class `0x02` Comm + Class `0x0A` Data) twin.
#[derive(Debug, Clone)]
pub struct CdcAcmChipTwin {
    core: SerialCore,
    last_break_ms: Option<u16>,
}

impl CdcAcmChipTwin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        let identity = UsbDeviceIdentity {
            vid: CDC_ACM_VID,
            pid: CDC_ACM_PID,
            bcd_device: 0x0100,
            device_class: USB_CLASS_CDC_COMM,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 64,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualCdcAcm".to_string(),
            serial_number: serial_number.into(),
        };
        let interfaces = vec![
            UsbInterfaceDesc {
                interface_number: 0,
                alternate_setting: 0,
                class: USB_CLASS_CDC_COMM,
                subclass: USB_SUBCLASS_ACM,
                protocol: 0x01,
                endpoints: vec![UsbEndpointDesc::interrupt_in(0x01, 16, 16)],
            },
            UsbInterfaceDesc {
                interface_number: 1,
                alternate_setting: 0,
                class: USB_CLASS_CDC_DATA,
                subclass: 0x00,
                protocol: 0x00,
                endpoints: vec![
                    UsbEndpointDesc::bulk_out(0x02, 64),
                    UsbEndpointDesc::bulk_in(0x02, 64),
                ],
            },
        ];
        Self {
            core: SerialCore::new(identity, interfaces),
            last_break_ms: None,
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.core.identity
    }
    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.core.interfaces
    }
    pub const fn line_coding(&self) -> SerialLineCoding {
        self.core.line_coding
    }
    pub const fn modem_lines(&self) -> ModemLines {
        self.core.modem
    }
    pub const fn last_break_ms(&self) -> Option<u16> {
        self.last_break_ms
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
        if setup.request_type() != USB_TYPE_CLASS {
            return Err(TwinError::Stalled);
        }
        match setup.b_request {
            0x20 => {
                if data_out.len() < 7 {
                    return Err(TwinError::Stalled);
                }
                let baud = u32::from_le_bytes([data_out[0], data_out[1], data_out[2], data_out[3]]);
                let stop_bits = match data_out[4] {
                    0 => SerialStopBits::One,
                    1 => SerialStopBits::OnePointFive,
                    2 => SerialStopBits::Two,
                    _ => return Err(TwinError::Stalled),
                };
                let parity = match data_out[5] {
                    0 => SerialParity::None,
                    1 => SerialParity::Odd,
                    2 => SerialParity::Even,
                    3 => SerialParity::Mark,
                    4 => SerialParity::Space,
                    _ => return Err(TwinError::Stalled),
                };
                self.core.line_coding = SerialLineCoding {
                    baud_rate: baud,
                    data_bits: data_out[6],
                    parity,
                    stop_bits,
                };
                Ok(Vec::new())
            }
            0x21 => {
                let lc = self.core.line_coding;
                let mut reply = Vec::with_capacity(7);
                reply.extend_from_slice(&lc.baud_rate.to_le_bytes());
                reply.push(match lc.stop_bits {
                    SerialStopBits::One => 0,
                    SerialStopBits::OnePointFive => 1,
                    SerialStopBits::Two => 2,
                });
                reply.push(match lc.parity {
                    SerialParity::None => 0,
                    SerialParity::Odd => 1,
                    SerialParity::Even => 2,
                    SerialParity::Mark => 3,
                    SerialParity::Space => 4,
                });
                reply.push(lc.data_bits);
                reply.truncate(usize::from(setup.w_length));
                Ok(reply)
            }
            0x22 => {
                self.core.modem.dtr = (setup.w_value & 0x01) != 0;
                self.core.modem.rts = (setup.w_value & 0x02) != 0;
                Ok(Vec::new())
            }
            0x23 => {
                self.last_break_ms = Some(setup.w_value);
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
