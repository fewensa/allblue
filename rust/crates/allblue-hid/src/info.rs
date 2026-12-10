use std::{fmt, io, sync::Arc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum HidBusType {
    #[default]
    Unknown,
    Usb,
    Bluetooth,
    BleHogp,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ALLBlueHidInfo {
    pub id: String,
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub release_number: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub bus_type: HidBusType,
    pub serial_number: Option<String>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// Maximum pure payload sizes, excluding any report ID byte.
    pub max_input_report_len: usize,
    pub max_output_report_len: usize,
    pub max_feature_report_len: usize,
}

impl ALLBlueHidInfo {
    /// Remove NUL padding from optional descriptors, preserving the ID and path.
    pub fn sanitize_metadata(&mut self) {
        for field in [
            &mut self.serial_number,
            &mut self.manufacturer,
            &mut self.product,
        ] {
            if let Some(mut text) = field.take() {
                if let Some(end) = text.find('\0') {
                    text.truncate(end);
                }
                *field = (!text.is_empty()).then_some(text);
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HidReport {
    pub report_id: u8,
    pub payload: Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum HidErrorCode {
    InvalidArg = -1,
    NotFound = -2,
    Permission = -3,
    Timeout = -4,
    Disconnected = -5,
    PacketTooBig = -6,
    Unsupported = -7,
    Busy = -8,
    Io = -9,
    Internal = -10,
    Cancelled = -11,
}

#[derive(Clone, Debug)]
pub struct HidError {
    pub code: HidErrorCode,
    pub message: String,
    pub os_error: Option<i32>,
}

pub type HidResult<T> = Result<T, HidError>;

impl HidError {
    pub(crate) fn new(code: HidErrorCode, msg: &str) -> Self {
        Self {
            code,
            message: msg.into(),
            os_error: None,
        }
    }
    pub(crate) fn disconnected() -> Self {
        Self::new(
            HidErrorCode::Disconnected,
            "HID device closed or disconnected",
        )
    }
}

impl fmt::Display for HidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for HidError {}
impl From<io::Error> for HidError {
    fn from(e: io::Error) -> Self {
        let code = match e.kind() {
            io::ErrorKind::NotFound => HidErrorCode::NotFound,
            io::ErrorKind::PermissionDenied => HidErrorCode::Permission,
            io::ErrorKind::TimedOut => HidErrorCode::Timeout,
            io::ErrorKind::WouldBlock | io::ErrorKind::ResourceBusy => HidErrorCode::Busy,
            io::ErrorKind::NotConnected | io::ErrorKind::UnexpectedEof => {
                HidErrorCode::Disconnected
            }
            _ => HidErrorCode::Io,
        };
        Self {
            code,
            message: e.to_string(),
            os_error: e.raw_os_error(),
        }
    }
}
impl From<allblue_pal::PalError> for HidError {
    fn from(e: allblue_pal::PalError) -> Self {
        let mut err = e
            .os_code
            .map(io::Error::from_raw_os_error)
            .map(Self::from)
            .unwrap_or_else(|| Self::new(HidErrorCode::Io, e.context));
        err.message = e.to_string();
        err
    }
}
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android",
    target_env = "ohos",
    test
))]
pub(crate) mod descriptor {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Copy, Clone, Default)]
    struct Globals {
        page: u32,
        size: usize,
        count: usize,
        id: u8,
    }

    #[derive(Default)]
    pub(crate) struct Layout {
        pub usage_page: u16,
        pub usage: u16,
        pub numbered: bool,
        pub max_bytes: [usize; 3],
        #[cfg(any(target_env = "ohos", test))]
        pub input_sizes: Vec<(u8, usize)>,
    }

    fn invalid() -> HidError {
        HidError::new(HidErrorCode::InvalidArg, "invalid HID report descriptor")
    }

    impl Layout {
        /// Accumulate bits per report type and ID, including constant padding.
        pub fn parse(mut bytes: &[u8]) -> HidResult<Self> {
            let mut out = Self::default();
            let mut globals = Globals::default();
            let mut stack = Vec::new();
            let mut first_usage = None;
            let mut app_seen = false;
            let mut depth = 0usize;
            let mut bits = BTreeMap::<(usize, u8), usize>::new();
            while let Some((&prefix, rest)) = bytes.split_first() {
                if prefix == 0xfe {
                    let len = *rest.first().ok_or_else(invalid)? as usize;
                    bytes = rest.get(2 + len..).ok_or_else(invalid)?;
                    continue;
                }
                let len = [0, 1, 2, 4][(prefix & 3) as usize];
                let (data, tail) = rest.split_at_checked(len).ok_or_else(invalid)?;
                bytes = tail;
                let mut raw = [0; 4];
                raw[..len].copy_from_slice(data);
                let value = u32::from_le_bytes(raw);
                match prefix & 0xfc {
                    0x04 => globals.page = value,
                    0x74 => globals.size = value as usize,
                    0x94 => globals.count = value as usize,
                    0x84 => {
                        globals.id = u8::try_from(value)
                            .ok()
                            .filter(|v| *v != 0)
                            .ok_or_else(invalid)?;
                        out.numbered = true;
                    }
                    0xa4 => stack.push(globals),
                    0xb4 => globals = stack.pop().ok_or_else(invalid)?,
                    0x08 | 0x18 if first_usage.is_none() => {
                        let page = if len == 4 { value >> 16 } else { globals.page };
                        first_usage = Some((page as u16, value as u16));
                    }
                    0xa0 => {
                        if depth == 0 && value == 1 && !app_seen {
                            (out.usage_page, out.usage) = first_usage.unwrap_or_default();
                            app_seen = true;
                        }
                        depth += 1;
                    }
                    0xc0 => depth = depth.checked_sub(1).ok_or_else(invalid)?,
                    tag @ (0x80 | 0x90 | 0xb0) => {
                        let kind = match tag {
                            0x80 => 0,
                            0x90 => 1,
                            _ => 2,
                        };
                        let n = bits.entry((kind, globals.id)).or_default();
                        *n = globals
                            .size
                            .checked_mul(globals.count)
                            .and_then(|v| n.checked_add(v))
                            .ok_or_else(invalid)?;
                        let size = n.div_ceil(8);
                        // Linux HID buffers are bounded, including for malformed descriptors.
                        if size > 16_384 {
                            return Err(invalid());
                        }
                        out.max_bytes[kind] = out.max_bytes[kind].max(size);
                    }
                    _ => {}
                }
                if prefix & 0x0c == 0 {
                    first_usage = None;
                }
            }
            if depth != 0 || !stack.is_empty() || bits.is_empty() {
                return Err(invalid());
            }
            #[cfg(any(target_env = "ohos", test))]
            {
                out.input_sizes = bits
                    .into_iter()
                    .filter(|((kind, _), _)| *kind == 0)
                    .map(|((_, id), bits)| (id, bits.div_ceil(8)))
                    .collect();
            }
            Ok(out)
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl From<allblue_pal::hid::Collection> for ALLBlueHidInfo {
    fn from(c: allblue_pal::hid::Collection) -> Self {
        use allblue_pal::hid::Bus;
        #[cfg(windows)]
        let lengths = c.lengths.map(|n| n.saturating_sub(1));
        #[cfg(target_os = "macos")]
        let lengths = c.lengths;
        let [input, output, feature] = lengths;
        let mut info = Self {
            id: c.path.clone(),
            path: c.path,
            vid: c.vid,
            pid: c.pid,
            release_number: c.release,
            usage_page: c.page,
            usage: c.usage,
            bus_type: match c.bus {
                Bus::Usb => HidBusType::Usb,
                Bus::Bluetooth => HidBusType::Bluetooth,
                Bus::BleHogp => HidBusType::BleHogp,
                Bus::Unknown => HidBusType::Unknown,
            },
            manufacturer: c.manufacturer,
            product: c.product,
            serial_number: c.serial,
            max_input_report_len: input,
            max_output_report_len: output,
            max_feature_report_len: feature,
        };
        info.sanitize_metadata();
        info
    }
}
