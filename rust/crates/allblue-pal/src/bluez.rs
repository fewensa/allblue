//! Property types consumed by the two BlueZ transports.
#[path = "bluez_snapshot.rs"]
pub mod snapshot;
use dbus::{
    arg::{Arg, ArgType, Dict, Get, Iter, Variant},
    Path, Signature,
};
use std::collections::BTreeMap;

pub type Props = BTreeMap<String, Property>;
pub type Interfaces = BTreeMap<String, Props>;
pub type ManagedObjects = BTreeMap<Path<'static>, Interfaces>;

pub enum Property {
    String(String),
    Strings(Vec<String>),
    Flag(bool),
    Rssi(i16),
    Uint32(u32),
    Bytes(Vec<u8>),
    Manufacturer(Vec<(u16, Vec<u8>)>),
    Other,
}

impl Property {
    pub fn text(&self) -> Option<&str> {
        if let Self::String(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn flag(&self) -> Option<bool> {
        if let Self::Flag(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    pub fn rssi(&self) -> Option<i16> {
        if let Self::Rssi(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub fn strings(&self) -> Option<&[String]> {
        if let Self::Strings(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

impl Arg for Property {
    const ARG_TYPE: ArgType = ArgType::Variant;
    fn signature() -> Signature<'static> {
        Variant::<bool>::signature()
    }
}

impl<'a> Get<'a> for Property {
    fn get(iter: &mut Iter<'a>) -> Option<Self> {
        let mut value = iter.recurse(ArgType::Variant)?;
        Some(match value.arg_type() {
            ArgType::String => Self::String(value.get()?),
            ArgType::Boolean => Self::Flag(value.get()?),
            ArgType::UInt32 => Self::Uint32(value.get()?),
            ArgType::Int16 => Self::Rssi(value.get()?),
            ArgType::Array => match &*value.signature() {
                "as" => Self::Strings(value.get()?),
                "ay" => Self::Bytes(value.get()?),
                "a{qv}" => {
                    let entries: Dict<u16, Variant<Iter<'_>>, Iter<'_>> = value.get()?;
                    let mut records = Vec::new();
                    for (id, mut item) in entries {
                        let data = item.0.get::<Vec<u8>>();
                        match (records.binary_search_by_key(&id, |(key, _)| *key), data) {
                            (Ok(i), Some(bytes)) => records[i].1 = bytes,
                            (Err(i), Some(bytes)) => records.insert(i, (id, bytes)),
                            (Ok(i), None) => {
                                records.remove(i);
                            }
                            (Err(_), None) => {}
                        }
                    }
                    Self::Manufacturer(records)
                }
                _ => Self::Other,
            },
            _ => Self::Other,
        })
    }
}

/// Send a BlueZ call independently of the concrete argument and reply tuple types.
pub fn request(
    connection: &dyn dbus::blocking::BlockingSender,
    path: &str,
    interface: &str,
    member: &str,
    args: &dyn dbus::arg::AppendAll,
    timeout: std::time::Duration,
) -> Result<dbus::Message, dbus::Error> {
    let mut message = dbus::Message::new_method_call("org.bluez", path, interface, member)
        .map_err(|e| dbus::Error::new_failed(&e))?;
    args.append(&mut dbus::arg::IterAppend::new(&mut message));
    connection.send_with_reply_and_block(message, timeout)
}
