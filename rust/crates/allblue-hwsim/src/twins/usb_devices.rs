use crate::twins::faults::{FragmentationPattern, NakInjector, TwinError, TwinResult};
use crate::twins::usb_proto::{
    handle_standard_get_descriptor, UsbDeviceIdentity, UsbEndpointDesc, UsbInterfaceDesc,
    UsbSetupPacket, USB_DIR_IN, USB_DIR_OUT, USB_RECIP_INTERFACE, USB_REQ_GET_INTERFACE,
    USB_REQ_SET_CONFIGURATION, USB_REQ_SET_INTERFACE, USB_TYPE_CLASS, USB_TYPE_STANDARD,
    USB_TYPE_VENDOR,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const USB_CLASS_PRINTER: u8 = 0x07;
pub const USB_PRINTER_SUBCLASS: u8 = 0x01;
pub const USB_PRINTER_PROTOCOL_BIDIR: u8 = 0x02;
pub const USB_CLASS_VENDOR: u8 = 0xFF;

pub const DEFAULT_PRINTER_VID: u16 = 0x0FE6;
pub const DEFAULT_PRINTER_PID: u16 = 0x811E;
pub const DEFAULT_PRINTER_EP_OUT: u8 = 0x01;
pub const DEFAULT_PRINTER_EP_IN: u8 = 0x82;

pub const PRINTER_REQ_GET_DEVICE_ID: u8 = 0x00;
pub const PRINTER_REQ_GET_PORT_STATUS: u8 = 0x01;
pub const PRINTER_REQ_SOFT_RESET: u8 = 0x02;
pub const DEFAULT_PRINTER_PORT_STATUS: u8 = 0x18;

pub const DEFAULT_VENDOR_VID: u16 = 0x1209;
pub const DEFAULT_VENDOR_PID: u16 = 0xA11B;

/// Deterministic USB Printer Class (`0x07`) twin with IEEE-1284 `GET_DEVICE_ID`,
/// serial discrimination for identical VID:PID units, Bulk IN/OUT, and NAK backpressure.
#[derive(Debug, Clone)]
pub struct UsbPrinter0x07Twin {
    identity: UsbDeviceIdentity,
    interfaces: Vec<UsbInterfaceDesc>,
    ieee1284_body: String,
    port_status: u8,
    connected: bool,
    configuration: u8,
    received_raster: Vec<u8>,
    bulk_in_queue: VecDeque<u8>,
    echo_enabled: bool,
    status_rules: Vec<(Vec<u8>, Vec<u8>)>,
    nak_out: NakInjector,
    nak_in: NakInjector,
    fragmentation: FragmentationPattern,
    unplug_after_out_bytes: Option<usize>,
}

impl UsbPrinter0x07Twin {
    pub fn new(serial_number: impl Into<String>) -> Self {
        let serial = serial_number.into();
        let identity = UsbDeviceIdentity {
            vid: DEFAULT_PRINTER_VID,
            pid: DEFAULT_PRINTER_PID,
            bcd_device: 0x0100,
            device_class: 0x00,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 64,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualThermal".to_string(),
            serial_number: serial.clone(),
        };
        let ieee1284_body = format!("MFG:ALLBlue;MDL:VirtualThermal;CMD:ESC;SN:{serial};");
        let interfaces = vec![UsbInterfaceDesc {
            interface_number: 0,
            alternate_setting: 0,
            class: USB_CLASS_PRINTER,
            subclass: USB_PRINTER_SUBCLASS,
            protocol: USB_PRINTER_PROTOCOL_BIDIR,
            endpoints: vec![
                UsbEndpointDesc::bulk_out(DEFAULT_PRINTER_EP_OUT, 64),
                UsbEndpointDesc::bulk_in(DEFAULT_PRINTER_EP_IN & 0x7F, 64),
            ],
        }];
        Self {
            identity,
            interfaces,
            ieee1284_body,
            port_status: DEFAULT_PRINTER_PORT_STATUS,
            connected: true,
            configuration: 1,
            received_raster: Vec::new(),
            bulk_in_queue: VecDeque::new(),
            echo_enabled: false,
            status_rules: Vec::new(),
            nak_out: NakInjector::default(),
            nak_in: NakInjector::default(),
            fragmentation: FragmentationPattern::None,
            unplug_after_out_bytes: None,
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.identity
    }

    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.interfaces
    }

    pub fn serial_number(&self) -> &str {
        &self.identity.serial_number
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn received_raster(&self) -> &[u8] {
        &self.received_raster
    }

    /// Encodes the IEEE-1284 Device ID string with 2-byte big-endian total length prefix.
    pub fn ieee1284_device_id(&self) -> Vec<u8> {
        let total = (2 + self.ieee1284_body.len()) as u16;
        let mut out = Vec::with_capacity(usize::from(total));
        out.extend_from_slice(&total.to_be_bytes());
        out.extend_from_slice(self.ieee1284_body.as_bytes());
        out
    }

    pub fn set_port_status(&mut self, status: u8) {
        self.port_status = status;
    }

    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.echo_enabled = enabled;
    }

    pub fn register_status_response(&mut self, trigger: Vec<u8>, response: Vec<u8>) {
        self.status_rules.push((trigger, response));
    }

    pub fn push_status_frame(&mut self, bytes: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.bulk_in_queue.extend(bytes.iter().copied());
        Ok(())
    }

    pub fn inject_nak_out(&mut self, count: usize) {
        self.nak_out.enqueue(count);
    }

    pub fn set_periodic_nak_out(&mut self, every_n: Option<usize>) {
        self.nak_out.set_periodic(every_n);
    }

    pub fn inject_nak_in(&mut self, count: usize) {
        self.nak_in.enqueue(count);
    }

    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }

    pub fn set_unplug_after_out_bytes(&mut self, limit: Option<usize>) {
        self.unplug_after_out_bytes = limit;
    }

    pub fn inject_unplug(&mut self) {
        self.connected = false;
    }

    pub fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        _data_out: &[u8],
    ) -> TwinResult<Vec<u8>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if let Some(desc) = handle_standard_get_descriptor(&setup, &self.identity, &self.interfaces)
        {
            return Ok(desc);
        }
        match (setup.bm_request_type, setup.b_request) {
            (rt, USB_REQ_SET_CONFIGURATION) if rt == (USB_DIR_OUT | USB_TYPE_STANDARD) => {
                self.configuration = (setup.w_value & 0xFF) as u8;
                Ok(Vec::new())
            }
            (rt, PRINTER_REQ_GET_DEVICE_ID)
                if rt == (USB_DIR_IN | USB_TYPE_CLASS | USB_RECIP_INTERFACE) =>
            {
                let mut id = self.ieee1284_device_id();
                id.truncate(usize::from(setup.w_length));
                Ok(id)
            }
            (rt, PRINTER_REQ_GET_PORT_STATUS)
                if rt == (USB_DIR_IN | USB_TYPE_CLASS | USB_RECIP_INTERFACE) =>
            {
                let mut status = vec![self.port_status];
                status.truncate(usize::from(setup.w_length));
                Ok(status)
            }
            (rt, PRINTER_REQ_SOFT_RESET)
                if rt == (USB_DIR_OUT | USB_TYPE_CLASS | USB_RECIP_INTERFACE) =>
            {
                self.bulk_in_queue.clear();
                self.nak_out.reset();
                self.nak_in.reset();
                Ok(Vec::new())
            }
            _ => Err(TwinError::Stalled),
        }
    }

    pub fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> TwinResult<usize> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if endpoint != DEFAULT_PRINTER_EP_OUT {
            return Err(TwinError::InvalidEndpoint(endpoint));
        }
        self.nak_out.check()?;

        if let Some(limit) = self.unplug_after_out_bytes {
            if self.received_raster.len().saturating_add(data.len()) > limit {
                let remain = limit.saturating_sub(self.received_raster.len());
                self.received_raster.extend_from_slice(&data[..remain]);
                self.connected = false;
                return Err(TwinError::Disconnected);
            }
        }

        self.received_raster.extend_from_slice(data);
        if let Some((_, reply)) = self
            .status_rules
            .iter()
            .find(|(trigger, _)| trigger.as_slice() == data)
            .cloned()
        {
            self.bulk_in_queue.extend(reply);
        } else if self.echo_enabled {
            self.bulk_in_queue.extend(data.iter().copied());
        }
        Ok(data.len())
    }

    pub fn bulk_in(&mut self, endpoint: u8, max_len: usize) -> TwinResult<Vec<u8>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if endpoint != DEFAULT_PRINTER_EP_IN {
            return Err(TwinError::InvalidEndpoint(endpoint));
        }
        self.nak_in.check()?;
        Ok(drain_fragmented(
            &mut self.bulk_in_queue,
            max_len,
            &mut self.fragmentation,
        ))
    }
}

/// Deterministic multi-interface USB Vendor Class (`0xFF`) composite bulk twin.
#[derive(Debug, Clone)]
pub struct UsbVendor0xFFTwin {
    identity: UsbDeviceIdentity,
    interfaces: Vec<UsbInterfaceDesc>,
    connected: bool,
    claimed_interfaces: BTreeSet<u8>,
    alt_settings: BTreeMap<u8, u8>,
    received_by_ep: BTreeMap<u8, Vec<u8>>,
    in_queues: BTreeMap<u8, VecDeque<u8>>,
    echo_pairs: BTreeMap<u8, u8>,
    vendor_requests: Vec<(UsbSetupPacket, Vec<u8>)>,
    nak_out: NakInjector,
    nak_in: NakInjector,
    fragmentation: FragmentationPattern,
    unplug_after_out_bytes: Option<usize>,
    total_out_bytes: usize,
}

impl UsbVendor0xFFTwin {
    /// Creates a composite 2-interface vendor bulk device:
    /// - Interface 0: aux bulk OUT `0x01` / IN `0x81`
    /// - Interface 1: primary stream bulk OUT `0x02` / IN `0x82`
    pub fn new(serial_number: impl Into<String>) -> Self {
        let identity = UsbDeviceIdentity {
            vid: DEFAULT_VENDOR_VID,
            pid: DEFAULT_VENDOR_PID,
            bcd_device: 0x0200,
            device_class: 0x00,
            device_subclass: 0x00,
            device_protocol: 0x00,
            max_packet_size0: 64,
            manufacturer: "ALLBlue".to_string(),
            product: "VirtualVendorComposite".to_string(),
            serial_number: serial_number.into(),
        };
        let interfaces = vec![
            UsbInterfaceDesc {
                interface_number: 0,
                alternate_setting: 0,
                class: USB_CLASS_VENDOR,
                subclass: 0x00,
                protocol: 0x00,
                endpoints: vec![
                    UsbEndpointDesc::bulk_out(0x01, 64),
                    UsbEndpointDesc::bulk_in(0x01, 64),
                ],
            },
            UsbInterfaceDesc {
                interface_number: 1,
                alternate_setting: 0,
                class: USB_CLASS_VENDOR,
                subclass: 0x01,
                protocol: 0x00,
                endpoints: vec![
                    UsbEndpointDesc::bulk_out(0x02, 512),
                    UsbEndpointDesc::bulk_in(0x02, 512),
                ],
            },
        ];
        Self {
            identity,
            interfaces,
            connected: true,
            claimed_interfaces: BTreeSet::new(),
            alt_settings: BTreeMap::from([(0, 0), (1, 0)]),
            received_by_ep: BTreeMap::new(),
            in_queues: BTreeMap::new(),
            echo_pairs: BTreeMap::new(),
            vendor_requests: Vec::new(),
            nak_out: NakInjector::default(),
            nak_in: NakInjector::default(),
            fragmentation: FragmentationPattern::None,
            unplug_after_out_bytes: None,
            total_out_bytes: 0,
        }
    }

    pub fn identity(&self) -> &UsbDeviceIdentity {
        &self.identity
    }

    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        &self.interfaces
    }

    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn claim_interface(&mut self, interface: u8) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if !self
            .interfaces
            .iter()
            .any(|i| i.interface_number == interface)
        {
            return Err(TwinError::InvalidInterface(interface));
        }
        self.claimed_interfaces.insert(interface);
        Ok(())
    }

    pub fn release_interface(&mut self, interface: u8) {
        self.claimed_interfaces.remove(&interface);
    }

    pub fn is_interface_claimed(&self, interface: u8) -> bool {
        self.claimed_interfaces.contains(&interface)
    }

    pub fn set_echo_pair(&mut self, out_ep: u8, in_ep: u8) {
        self.echo_pairs.insert(out_ep, in_ep);
    }

    pub fn received_on_endpoint(&self, out_ep: u8) -> &[u8] {
        self.received_by_ep
            .get(&out_ep)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn vendor_requests(&self) -> &[(UsbSetupPacket, Vec<u8>)] {
        &self.vendor_requests
    }

    pub fn push_in_data(&mut self, in_ep: u8, data: &[u8]) -> TwinResult<()> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        self.endpoint_interface(in_ep)?;
        self.in_queues
            .entry(in_ep)
            .or_default()
            .extend(data.iter().copied());
        Ok(())
    }

    pub fn inject_nak_out(&mut self, count: usize) {
        self.nak_out.enqueue(count);
    }

    pub fn inject_nak_in(&mut self, count: usize) {
        self.nak_in.enqueue(count);
    }

    pub fn set_fragmentation(&mut self, pattern: FragmentationPattern) {
        self.fragmentation = pattern;
    }

    pub fn set_unplug_after_out_bytes(&mut self, limit: Option<usize>) {
        self.unplug_after_out_bytes = limit;
    }

    pub fn inject_unplug(&mut self) {
        self.connected = false;
    }

    pub fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        data_out: &[u8],
    ) -> TwinResult<Vec<u8>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if let Some(desc) = handle_standard_get_descriptor(&setup, &self.identity, &self.interfaces)
        {
            return Ok(desc);
        }
        if setup.request_type() == USB_TYPE_STANDARD {
            match setup.b_request {
                USB_REQ_SET_CONFIGURATION => return Ok(Vec::new()),
                USB_REQ_SET_INTERFACE => {
                    let ifc = (setup.w_index & 0xFF) as u8;
                    let alt = (setup.w_value & 0xFF) as u8;
                    if !self
                        .interfaces
                        .iter()
                        .any(|i| i.interface_number == ifc && i.alternate_setting == alt)
                    {
                        return Err(TwinError::InvalidInterface(ifc));
                    }
                    self.alt_settings.insert(ifc, alt);
                    return Ok(Vec::new());
                }
                USB_REQ_GET_INTERFACE => {
                    let ifc = (setup.w_index & 0xFF) as u8;
                    let alt = *self
                        .alt_settings
                        .get(&ifc)
                        .ok_or(TwinError::InvalidInterface(ifc))?;
                    let mut out = vec![alt];
                    out.truncate(usize::from(setup.w_length));
                    return Ok(out);
                }
                _ => return Err(TwinError::Stalled),
            }
        }
        if setup.request_type() == USB_TYPE_VENDOR {
            self.vendor_requests.push((setup, data_out.to_vec()));
            if setup.is_in() {
                let mut reply = vec![setup.b_request, (setup.w_value & 0xFF) as u8];
                reply.truncate(usize::from(setup.w_length));
                return Ok(reply);
            }
            return Ok(Vec::new());
        }
        Err(TwinError::Stalled)
    }

    pub fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> TwinResult<usize> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if (endpoint & USB_DIR_IN) != 0 {
            return Err(TwinError::InvalidEndpoint(endpoint));
        }
        let _ifc = self.endpoint_interface(endpoint)?;
        self.nak_out.check()?;

        if let Some(limit) = self.unplug_after_out_bytes {
            if self.total_out_bytes.saturating_add(data.len()) > limit {
                let remain = limit.saturating_sub(self.total_out_bytes);
                self.received_by_ep
                    .entry(endpoint)
                    .or_default()
                    .extend_from_slice(&data[..remain]);
                self.total_out_bytes = self.total_out_bytes.saturating_add(remain);
                self.connected = false;
                return Err(TwinError::Disconnected);
            }
        }

        self.total_out_bytes = self.total_out_bytes.saturating_add(data.len());
        self.received_by_ep
            .entry(endpoint)
            .or_default()
            .extend_from_slice(data);
        if let Some(&in_ep) = self.echo_pairs.get(&endpoint) {
            self.in_queues
                .entry(in_ep)
                .or_default()
                .extend(data.iter().copied());
        }
        Ok(data.len())
    }

    pub fn bulk_in(&mut self, endpoint: u8, max_len: usize) -> TwinResult<Vec<u8>> {
        if !self.connected {
            return Err(TwinError::Disconnected);
        }
        if (endpoint & USB_DIR_IN) == 0 {
            return Err(TwinError::InvalidEndpoint(endpoint));
        }
        let _ifc = self.endpoint_interface(endpoint)?;
        self.nak_in.check()?;
        let queue = self.in_queues.entry(endpoint).or_default();
        Ok(drain_fragmented(queue, max_len, &mut self.fragmentation))
    }

    fn endpoint_interface(&self, endpoint: u8) -> TwinResult<u8> {
        self.interfaces
            .iter()
            .find(|ifc| ifc.endpoints.iter().any(|ep| ep.address == endpoint))
            .map(|ifc| ifc.interface_number)
            .ok_or(TwinError::InvalidEndpoint(endpoint))
    }
}

fn drain_fragmented(
    queue: &mut VecDeque<u8>,
    max_len: usize,
    fragmentation: &mut FragmentationPattern,
) -> Vec<u8> {
    if queue.is_empty() || max_len == 0 {
        return Vec::new();
    }
    let available = queue.len().min(max_len);
    let take_len = match fragmentation {
        FragmentationPattern::None => available,
        FragmentationPattern::Fixed(size) => available.min((*size).max(1)),
        FragmentationPattern::Sequence { sizes, cursor } => {
            if sizes.is_empty() {
                available
            } else {
                let step = sizes[*cursor % sizes.len()].max(1);
                *cursor = (*cursor + 1) % sizes.len();
                available.min(step)
            }
        }
    };
    let mut out = Vec::with_capacity(take_len);
    for _ in 0..take_len {
        if let Some(byte) = queue.pop_front() {
            out.push(byte);
        }
    }
    out
}
