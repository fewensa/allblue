use crate::{Characteristic, DiscoveredService, ResolvedProfile, Uuid, WritePropertyMode};
use allblue_core::{Error, ErrorCode, Result, WriteMode};

#[derive(Clone, Debug)]
pub enum BleUuidMatch {
    Exact(Uuid),
    Prefix(String),
    Pattern(String),
}
impl BleUuidMatch {
    pub fn exact(value: &str) -> Result<Self> {
        Ok(Self::Exact(value.parse()?))
    }
    pub fn prefix(value: &str) -> Result<Self> {
        selector(value, false).map(Self::Prefix)
    }
    pub fn pattern(value: &str) -> Result<Self> {
        selector(value, true).map(Self::Pattern)
    }
    fn matches(&self, uuid: Uuid) -> bool {
        match self {
            Self::Exact(wanted) => *wanted == uuid,
            Self::Prefix(prefix) => uuid.to_string().starts_with(prefix),
            Self::Pattern(pattern) => glob(pattern.as_bytes(), uuid.to_string().as_bytes()),
        }
    }
}
fn selector(value: &str, wildcards: bool) -> Result<String> {
    if value.is_empty()
        || value.len() > 72
        || !value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || c == b'-' || wildcards && matches!(c, b'*' | b'?'))
    {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Invalid BLE UUID selector",
        ));
    }
    Ok(value.to_ascii_lowercase())
}
// Each row describes which prefixes of the canonical UUID match so far.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let mut row = [false; 37];
    row[0] = true;
    for &p in pattern {
        let mut previous = row[0];
        row[0] &= p == b'*';
        for (i, &ch) in text.iter().enumerate() {
            let old = row[i + 1];
            row[i + 1] = if p == b'*' {
                row[i] || old
            } else {
                previous && (p == b'?' || p == ch)
            };
            previous = old;
        }
    }
    row[text.len()]
}

#[derive(Clone, Debug)]
pub struct BleProfileCandidate {
    pub service: BleUuidMatch,
    pub write: BleUuidMatch,
    pub notify: Option<BleUuidMatch>,
    pub flow: Option<BleUuidMatch>,
}

fn characteristic<'a>(
    chars: &'a [Characteristic],
    selector: &BleUuidMatch,
    property: impl Fn(&Characteristic) -> bool,
) -> Vec<&'a Characteristic> {
    chars
        .iter()
        .filter(|c| selector.matches(c.uuid) && property(c))
        .collect()
}

pub(crate) fn resolve(
    candidates: &[BleProfileCandidate],
    services: &[DiscoveredService],
    property: WritePropertyMode,
) -> Result<Option<ResolvedProfile>> {
    let ambiguous = || Error::new(ErrorCode::InvalidArg, "Ambiguous BLE profile candidate");
    for candidate in candidates {
        let mut found = None;
        for service in services
            .iter()
            .filter(|s| candidate.service.matches(s.uuid))
        {
            let chars = &service.characteristics;
            let write = characteristic(chars, &candidate.write, |c| {
                c.write_property(property).is_some()
            });
            let optional = |selector: &Option<BleUuidMatch>| match selector {
                None => vec![None],
                Some(s) => characteristic(chars, s, Characteristic::notifiable)
                    .into_iter()
                    .map(|c| Some(c.uuid))
                    .collect(),
            };
            let notify = optional(&candidate.notify);
            let flow = optional(&candidate.flow);
            for w in write {
                for &n in &notify {
                    for &f in &flow {
                        if n.is_some() && n == f {
                            continue;
                        }
                        if found.is_some() {
                            return Err(ambiguous());
                        }
                        found = Some(ResolvedProfile {
                            service_uuid: service.uuid,
                            write_uuid: w.uuid,
                            write_property: w.write_property(property).ok_or_else(ambiguous)?,
                            notify_uuid: n,
                            flow_uuid: f,
                            write_mode: if f == Some(Uuid::assigned(0xff03))
                                && service.uuid == Uuid::assigned(0xff00)
                            {
                                WriteMode::IvtFf03
                            } else {
                                WriteMode::Chunked
                            },
                        });
                    }
                }
            }
        }
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}
