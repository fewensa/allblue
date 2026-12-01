use std::fmt;

/// Deterministic error returned by virtual firmware protocol twins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwinError {
    Disconnected,
    CreditExhausted,
    CccdOrderViolation {
        expected: &'static str,
        got: &'static str,
    },
    PacketTooBig {
        len: usize,
        max: usize,
    },
    NakBackpressure,
    Stalled,
    InvalidEndpoint(u8),
    InvalidInterface(u8),
    InvalidReportId(u8),
    InvalidUuid(String),
    InvalidArgument(String),
}

impl fmt::Display for TwinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => f.write_str("virtual device disconnected"),
            Self::CreditExhausted => f.write_str("peer flow-control credits exhausted"),
            Self::CccdOrderViolation { expected, got } => {
                write!(
                    f,
                    "CCCD enable order violation: expected {expected} before {got}"
                )
            }
            Self::PacketTooBig { len, max } => {
                write!(f, "packet length {len} exceeds maximum {max}")
            }
            Self::NakBackpressure => f.write_str("endpoint returned NAK backpressure"),
            Self::Stalled => f.write_str("endpoint stalled request"),
            Self::InvalidEndpoint(ep) => write!(f, "invalid USB endpoint 0x{ep:02X}"),
            Self::InvalidInterface(ifc) => write!(f, "invalid USB interface {ifc}"),
            Self::InvalidReportId(id) => write!(f, "invalid HID report ID 0x{id:02X}"),
            Self::InvalidUuid(uuid) => write!(f, "unknown GATT/SDP UUID: {uuid}"),
            Self::InvalidArgument(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for TwinError {}

pub type TwinResult<T> = Result<T, TwinError>;

/// Byte order of the 6-byte Bluetooth MAC inside advertising manufacturer data.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MacByteOrder {
    #[default]
    BigEndian,
    LittleEndian,
}

/// Builds BLE advertising manufacturer-specific data `[company_lo, company_hi, mac[0..6]]`.
pub fn build_manufacturer_mac_data(company_id: u16, mac: [u8; 6], order: MacByteOrder) -> Vec<u8> {
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&company_id.to_le_bytes());
    match order {
        MacByteOrder::BigEndian => out.extend_from_slice(&mac),
        MacByteOrder::LittleEndian => {
            for byte in mac.iter().rev() {
                out.push(*byte);
            }
        }
    }
    out
}

/// Extracts a 6-byte hardware MAC from manufacturer data offset `[2..8]`.
pub fn extract_manufacturer_mac(data: &[u8], order: MacByteOrder) -> Option<[u8; 6]> {
    let slice = data.get(2..8)?;
    let mut mac = [0u8; 6];
    match order {
        MacByteOrder::BigEndian => mac.copy_from_slice(slice),
        MacByteOrder::LittleEndian => {
            for (dst, src) in mac.iter_mut().zip(slice.iter().rev()) {
                *dst = *src;
            }
        }
    }
    Some(mac)
}

/// Deterministic chunk fragmentation rule for outbound twin streams/notifications.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum FragmentationPattern {
    #[default]
    None,
    Fixed(usize),
    Sequence {
        sizes: Vec<usize>,
        cursor: usize,
    },
}

impl FragmentationPattern {
    pub fn sequence(sizes: Vec<usize>) -> Self {
        Self::Sequence { sizes, cursor: 0 }
    }

    pub fn split_chunks(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        if data.is_empty() {
            return Vec::new();
        }
        match self {
            Self::None => vec![data.to_vec()],
            Self::Fixed(size) => {
                let step = (*size).max(1);
                data.chunks(step).map(<[u8]>::to_vec).collect()
            }
            Self::Sequence { sizes, cursor } => {
                if sizes.is_empty() {
                    return vec![data.to_vec()];
                }
                let mut chunks = Vec::new();
                let mut offset = 0;
                while offset < data.len() {
                    let step = sizes[*cursor % sizes.len()].max(1);
                    *cursor = (*cursor + 1) % sizes.len();
                    let end = (offset + step).min(data.len());
                    chunks.push(data[offset..end].to_vec());
                    offset = end;
                }
                chunks
            }
        }
    }
}

/// Deterministic NAK backpressure injector for USB bulk/control endpoints.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NakInjector {
    pending_naks: usize,
    nak_every_n: Option<usize>,
    counter: usize,
}

impl NakInjector {
    pub fn enqueue(&mut self, count: usize) {
        self.pending_naks = self.pending_naks.saturating_add(count);
    }

    pub fn set_periodic(&mut self, every_n: Option<usize>) {
        self.nak_every_n = every_n.filter(|&n| n > 0);
        self.counter = 0;
    }

    pub fn reset(&mut self) {
        self.pending_naks = 0;
        self.counter = 0;
    }

    pub fn check(&mut self) -> TwinResult<()> {
        if self.pending_naks > 0 {
            self.pending_naks -= 1;
            return Err(TwinError::NakBackpressure);
        }
        if let Some(period) = self.nak_every_n {
            self.counter += 1;
            if self.counter % period == 0 {
                return Err(TwinError::NakBackpressure);
            }
        }
        Ok(())
    }
}
