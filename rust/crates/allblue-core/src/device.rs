#[repr(i32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transport {
    #[default]
    All = 0,
    Ble = 1,
    Classic = 2,
    Usb = 3,
    Serial = 4,
    Net = 5,
}

impl Transport {
    pub const CONCRETE: [Self; 5] = [Self::Ble, Self::Classic, Self::Usb, Self::Serial, Self::Net];

    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Ble => "ble",
            Self::Classic => "classic",
            Self::Usb => "usb",
            Self::Serial => "serial",
            Self::Net => "net",
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BleDetail {
    /// Address reported by the OS. An opaque platform ID is never an address.
    pub address: Option<String>,
    pub local_name: Option<String>,
    pub tx_power_level: Option<i16>,
    pub service_data: Vec<(String, Vec<u8>)>,
    pub rssi: i16,
    pub connectable: bool,
    pub service_uuids: Vec<String>,
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassicDetail {
    pub class_of_device: Option<u32>,
    pub paired: bool,
    pub rssi: Option<i16>,
    pub spp_uuids: Vec<String>,
    pub mfi_protocols: Vec<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UsbDetail {
    pub vid: u16,
    pub pid: u16,
    pub serial_number: Option<String>,
    pub interface_number: Option<u8>,
    pub device_name: Option<String>,
    pub interfaces: Vec<UsbInterfaceDescriptor>,
}

/// Interface descriptor available from the Android host before a device grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbInterfaceDescriptor {
    pub number: u8,
    pub alternate_setting: u8,
    pub class_code: u8,
    pub subclass_code: u8,
    pub protocol_code: u8,
    pub endpoint_count: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialDetail {
    pub path: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub serial_number: Option<String>,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetProtocol {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetDetail {
    pub host: String,
    pub port: u16,
    pub protocol: NetProtocol,
    pub interface_name: Option<String>,
    pub interface_index: Option<u32>,
    pub network_handle: Option<u64>,
    pub hostname: Option<String>,
    pub service_instance_name: Option<String>,
    pub service_type: Option<String>,
    pub txt_records: Vec<(String, Vec<u8>)>,
    pub raw_probe_response: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceDetail {
    Ble(BleDetail),
    Classic(ClassicDetail),
    Usb(UsbDetail),
    Serial(SerialDetail),
    Net(NetDetail),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ALLBlueDevice {
    pub id: String,
    pub name: Option<String>,
    pub transport: Transport,
    pub detail: DeviceDetail,
}

/// Read a device-supplied display string up to its first NUL byte.
/// Use this for descriptive text only. Identifiers must retain their exact value.
pub fn device_text(value: &str) -> Option<&str> {
    let text = value.split('\0').next().unwrap_or_default();
    (!text.is_empty()).then_some(text)
}

/// Remove NUL padding from an owned device display string.
pub fn sanitize_device_text(mut value: String) -> Option<String> {
    value.truncate(device_text(&value)?.len());
    Some(value)
}
