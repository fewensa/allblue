//! Metadata queried from a native HID collection.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Bus {
    #[default]
    Unknown,
    Usb,
    Bluetooth,
    BleHogp,
}

#[derive(Default)]
pub struct Collection {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub release: u16,
    pub page: u16,
    pub usage: u16,
    pub bus: Bus,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// Native buffer lengths for input, output and feature reports.
    pub lengths: [usize; 3],
}
