#![forbid(unsafe_code)]
use allblue_core::ChannelConfig;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataBits {
    Five = 5,
    Six,
    Seven,
    #[default]
    Eight,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Parity {
    #[default]
    None,
    Odd,
    Even,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopBits {
    #[default]
    One = 1,
    Two,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SerialFlowControl {
    #[default]
    None,
    RtsCts,
    XonXoff,
}

#[derive(Clone)]
pub struct SerialEndpoint {
    pub path: String,
    pub baud_rate: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow_control: SerialFlowControl,
    /// Borrowed USB host descriptor. The supplying backend manages duplication.
    pub android_fd: Option<i32>,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub channel: ChannelConfig,
}

impl SerialEndpoint {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Self::default()
        }
    }
}

impl Default for SerialEndpoint {
    fn default() -> Self {
        Self {
            path: String::new(),
            baud_rate: 115_200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: SerialFlowControl::None,
            android_fd: None,
            vid: None,
            pid: None,
            channel: ChannelConfig::default(),
        }
    }
}
