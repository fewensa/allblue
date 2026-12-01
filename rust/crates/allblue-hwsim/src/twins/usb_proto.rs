/// Standard USB direction and request-type bitmasks.
pub const USB_DIR_OUT: u8 = 0x00;
pub const USB_DIR_IN: u8 = 0x80;
pub const USB_TYPE_MASK: u8 = 0x60;
pub const USB_TYPE_STANDARD: u8 = 0x00;
pub const USB_TYPE_CLASS: u8 = 0x20;
pub const USB_TYPE_VENDOR: u8 = 0x40;
pub const USB_RECIP_MASK: u8 = 0x1F;
pub const USB_RECIP_DEVICE: u8 = 0x00;
pub const USB_RECIP_INTERFACE: u8 = 0x01;
pub const USB_RECIP_ENDPOINT: u8 = 0x02;

/// Standard USB device requests.
pub const USB_REQ_GET_DESCRIPTOR: u8 = 0x06;
pub const USB_REQ_SET_CONFIGURATION: u8 = 0x09;
pub const USB_REQ_GET_INTERFACE: u8 = 0x0A;
pub const USB_REQ_SET_INTERFACE: u8 = 0x0B;

/// Standard USB descriptor type codes.
pub const USB_DT_DEVICE: u8 = 0x01;
pub const USB_DT_CONFIG: u8 = 0x02;
pub const USB_DT_STRING: u8 = 0x03;
pub const USB_DT_INTERFACE: u8 = 0x04;
pub const USB_DT_ENDPOINT: u8 = 0x05;

/// USB endpoint transfer types (`bmAttributes & 0x03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum UsbTransferType {
    Control = 0,
    Isochronous = 1,
    Bulk = 2,
    Interrupt = 3,
}

/// 8-byte USB Control Transfer Setup Packet (USB 2.0 section 9.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbSetupPacket {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

impl UsbSetupPacket {
    pub const fn new(
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        w_length: u16,
    ) -> Self {
        Self {
            bm_request_type,
            b_request,
            w_value,
            w_index,
            w_length,
        }
    }

    pub const fn from_bytes(bytes: [u8; 8]) -> Self {
        Self {
            bm_request_type: bytes[0],
            b_request: bytes[1],
            w_value: u16::from_le_bytes([bytes[2], bytes[3]]),
            w_index: u16::from_le_bytes([bytes[4], bytes[5]]),
            w_length: u16::from_le_bytes([bytes[6], bytes[7]]),
        }
    }

    pub const fn to_bytes(self) -> [u8; 8] {
        let val = self.w_value.to_le_bytes();
        let idx = self.w_index.to_le_bytes();
        let len = self.w_length.to_le_bytes();
        [
            self.bm_request_type,
            self.b_request,
            val[0],
            val[1],
            idx[0],
            idx[1],
            len[0],
            len[1],
        ]
    }

    pub const fn is_in(self) -> bool {
        (self.bm_request_type & USB_DIR_IN) != 0
    }

    pub const fn request_type(self) -> u8 {
        self.bm_request_type & USB_TYPE_MASK
    }

    pub const fn recipient(self) -> u8 {
        self.bm_request_type & USB_RECIP_MASK
    }
}

/// USB endpoint descriptor metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbEndpointDesc {
    pub address: u8,
    pub transfer_type: UsbTransferType,
    pub max_packet_size: u16,
    pub interval: u8,
}

impl UsbEndpointDesc {
    pub const fn bulk_out(address: u8, max_packet_size: u16) -> Self {
        Self {
            address: address & 0x7F,
            transfer_type: UsbTransferType::Bulk,
            max_packet_size,
            interval: 0,
        }
    }

    pub const fn bulk_in(address: u8, max_packet_size: u16) -> Self {
        Self {
            address: address | USB_DIR_IN,
            transfer_type: UsbTransferType::Bulk,
            max_packet_size,
            interval: 0,
        }
    }

    pub const fn interrupt_in(address: u8, max_packet_size: u16, interval: u8) -> Self {
        Self {
            address: address | USB_DIR_IN,
            transfer_type: UsbTransferType::Interrupt,
            max_packet_size,
            interval,
        }
    }

    pub fn encode(&self) -> [u8; 7] {
        let mps = self.max_packet_size.to_le_bytes();
        [
            7,
            USB_DT_ENDPOINT,
            self.address,
            self.transfer_type as u8,
            mps[0],
            mps[1],
            self.interval,
        ]
    }
}

/// USB interface descriptor metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbInterfaceDesc {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub endpoints: Vec<UsbEndpointDesc>,
}

/// USB device identity fields used to emit standard binary descriptors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDeviceIdentity {
    pub vid: u16,
    pub pid: u16,
    pub bcd_device: u16,
    pub device_class: u8,
    pub device_subclass: u8,
    pub device_protocol: u8,
    pub max_packet_size0: u8,
    pub manufacturer: String,
    pub product: String,
    pub serial_number: String,
}

impl UsbDeviceIdentity {
    /// Encodes the 18-byte USB 2.0 Device Descriptor.
    pub fn encode_device_descriptor(&self, num_configurations: u8) -> [u8; 18] {
        let vid = self.vid.to_le_bytes();
        let pid = self.pid.to_le_bytes();
        let bcd = self.bcd_device.to_le_bytes();
        [
            18,
            USB_DT_DEVICE,
            0x00,
            0x02, // USB 2.00
            self.device_class,
            self.device_subclass,
            self.device_protocol,
            self.max_packet_size0,
            vid[0],
            vid[1],
            pid[0],
            pid[1],
            bcd[0],
            bcd[1],
            1, // iManufacturer
            2, // iProduct
            3, // iSerialNumber
            num_configurations,
        ]
    }
}

/// Encodes a USB Configuration Descriptor together with all Interface and Endpoint descriptors.
pub fn encode_config_descriptor(interfaces: &[UsbInterfaceDesc], config_value: u8) -> Vec<u8> {
    let mut body = Vec::new();
    let mut unique_interfaces = Vec::new();
    for ifc in interfaces {
        if !unique_interfaces.contains(&ifc.interface_number) {
            unique_interfaces.push(ifc.interface_number);
        }
        body.extend_from_slice(&[
            9,
            USB_DT_INTERFACE,
            ifc.interface_number,
            ifc.alternate_setting,
            ifc.endpoints.len() as u8,
            ifc.class,
            ifc.subclass,
            ifc.protocol,
            0, // iInterface
        ]);
        for ep in &ifc.endpoints {
            body.extend_from_slice(&ep.encode());
        }
    }
    let total_len = (9 + body.len()) as u16;
    let total = total_len.to_le_bytes();
    let mut out = Vec::with_capacity(usize::from(total_len));
    out.extend_from_slice(&[
        9,
        USB_DT_CONFIG,
        total[0],
        total[1],
        unique_interfaces.len() as u8,
        config_value,
        0,    // iConfiguration
        0x80, // Bus-powered
        50,   // 100 mA
    ]);
    out.extend_from_slice(&body);
    out
}

/// Encodes a USB UTF-16LE String Descriptor.
pub fn encode_string_descriptor(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().take(126).collect();
    let len = (2 + units.len() * 2) as u8;
    let mut out = Vec::with_capacity(usize::from(len));
    out.push(len);
    out.push(USB_DT_STRING);
    for unit in units {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Encodes the USB String Descriptor index 0 (English US 0x0409).
pub const fn encode_langid_descriptor() -> [u8; 4] {
    [4, USB_DT_STRING, 0x09, 0x04]
}

/// Serves standard `GET_DESCRIPTOR` requests, truncated to `setup.w_length`.
pub fn handle_standard_get_descriptor(
    setup: &UsbSetupPacket,
    identity: &UsbDeviceIdentity,
    interfaces: &[UsbInterfaceDesc],
) -> Option<Vec<u8>> {
    if !setup.is_in()
        || setup.request_type() != USB_TYPE_STANDARD
        || setup.b_request != USB_REQ_GET_DESCRIPTOR
    {
        return None;
    }
    let desc_type = (setup.w_value >> 8) as u8;
    let desc_index = (setup.w_value & 0xFF) as u8;
    let mut payload = match desc_type {
        USB_DT_DEVICE => identity.encode_device_descriptor(1).to_vec(),
        USB_DT_CONFIG if desc_index == 0 => encode_config_descriptor(interfaces, 1),
        USB_DT_STRING => match desc_index {
            0 => encode_langid_descriptor().to_vec(),
            1 => encode_string_descriptor(&identity.manufacturer),
            2 => encode_string_descriptor(&identity.product),
            3 => encode_string_descriptor(&identity.serial_number),
            _ => return None,
        },
        _ => return None,
    };
    payload.truncate(usize::from(setup.w_length));
    Some(payload)
}
