#![forbid(unsafe_code)]

use std::{fmt, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MacAddress(pub [u8; 6]);

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{g:02X}")
    }
}

pub type MacParser = dyn Fn(Option<&str>, u16, &[u8]) -> Option<[u8; 6]> + Send + Sync;

#[derive(Clone)]
pub enum MacExtractor {
    StandardBigEndian {
        offset: usize,
    },
    ReversedLittleEndian {
        offset: usize,
    },
    PrefixFiltered {
        rules: Vec<(String, Box<MacExtractor>)>,
        fallback: Option<Box<MacExtractor>>,
    },
    Custom(Arc<MacParser>),
}

impl Default for MacExtractor {
    fn default() -> Self {
        Self::StandardBigEndian { offset: 0 }
    }
}

impl MacExtractor {
    /// The company ID has already been separated from the manufacturer payload.
    pub fn extract(
        &self,
        name: Option<&str>,
        company_id: u16,
        payload: &[u8],
    ) -> Option<MacAddress> {
        match self {
            Self::StandardBigEndian { offset } | Self::ReversedLittleEndian { offset } => {
                let mut address: [u8; 6] = payload.get(*offset..)?.get(..6)?.try_into().ok()?;
                if matches!(self, Self::ReversedLittleEndian { .. }) {
                    address.reverse();
                }
                Some(MacAddress(address))
            }
            Self::PrefixFiltered { rules, fallback } => rules
                .iter()
                .find(|(prefix, _)| name.is_some_and(|n| n.starts_with(prefix)))
                .map(|(_, extractor)| extractor.as_ref())
                .or(fallback.as_deref())?
                .extract(name, company_id, payload),
            Self::Custom(parser) => parser(name, company_id, payload).map(MacAddress),
        }
    }
}
