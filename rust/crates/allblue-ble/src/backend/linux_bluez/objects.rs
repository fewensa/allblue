use super::bus::{Interfaces, Objects, Props, ADAPTER, CHARACTERISTIC, DEVICE, SERVICE};
use crate::{Advertisement, BleDetail, Characteristic, DiscoveredService, Uuid};
use allblue_core::{Error, ErrorCode, Result};
use std::collections::{BTreeMap, HashMap};
use zbus::zvariant::OwnedValue;

pub(super) fn string<'a>(props: &'a Props, key: &str) -> Option<&'a str> {
    props.get(key)?.try_into().ok()
}

pub(super) fn flag(props: &Props, key: &str) -> bool {
    props
        .get(key)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
}

fn strings(props: &Props, key: &str) -> Vec<String> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok()?.try_into().ok())
        .unwrap_or_default()
}

pub(super) fn adapter(objects: &Objects) -> Result<String> {
    let mut adapters = objects
        .iter()
        .filter_map(|(p, ifaces)| Some((p, ifaces.get(ADAPTER)?)))
        .peekable();
    if adapters.peek().is_none() {
        return Err(Error::new(ErrorCode::Unsupported, "No Bluetooth adapter"));
    }
    adapters
        .find(|(_, props)| flag(props, "Powered"))
        .map(|(p, _)| p.to_string())
        .ok_or_else(|| Error::new(ErrorCode::Io, "Bluetooth adapter is powered off"))
}

pub(super) fn child(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|suffix| suffix.starts_with('/'))
}

pub(super) fn advertisement(path: &str, props: &Props) -> Advertisement {
    let manufacturers: HashMap<u16, OwnedValue> = props
        .get("ManufacturerData")
        .and_then(|v| v.try_clone().ok()?.try_into().ok())
        .unwrap_or_default();
    let mut manufacturer_data: Vec<_> = manufacturers
        .into_iter()
        .filter_map(|(id, v)| Some((id, v.try_into().ok()?)))
        .collect();
    manufacturer_data.sort_by_key(|(id, _)| *id);
    Advertisement {
        id: string(props, "Address").unwrap_or(path).to_owned(),
        name: string(props, "Alias")
            .or_else(|| string(props, "Name"))
            .map(str::to_owned),
        detail: BleDetail {
            rssi: props
                .get("RSSI")
                .and_then(|v| v.try_into().ok())
                .unwrap_or(i16::MIN),
            connectable: true,
            service_uuids: strings(props, "UUIDs"),
            manufacturer_data,
        },
    }
}

pub(super) fn device<'a>(
    objects: &'a Objects,
    parent: &str,
    id: &str,
) -> Result<(String, &'a Props)> {
    objects
        .iter()
        .filter(|(p, _)| child(p, parent))
        .find_map(|(p, ifaces)| {
            let props = ifaces.get(DEVICE)?;
            (p.as_str() == id
                || string(props, "Address").is_some_and(|a| a.eq_ignore_ascii_case(id)))
            .then(|| (p.to_string(), props))
        })
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Bluetooth device was not found"))
}

fn uuid(ifaces: &Interfaces, iface: &str) -> Option<Uuid> {
    string(ifaces.get(iface)?, "UUID")?.parse().ok()
}

#[derive(Default)]
pub(super) struct Table {
    pub services: Vec<DiscoveredService>,
    paths: BTreeMap<(Uuid, Uuid), String>,
}

impl Table {
    pub fn from_objects(objects: &Objects, device: &str) -> Self {
        let mut services = Vec::new();
        let mut paths = BTreeMap::new();
        for (path, ifaces) in objects.iter().filter(|(p, _)| child(p, device)) {
            let Some(service) = uuid(ifaces, SERVICE) else {
                continue;
            };
            let mut characteristics = Vec::new();
            for (p, entries) in objects.iter().filter(|(p, _)| child(p, path)) {
                let Some(id) = uuid(entries, CHARACTERISTIC) else {
                    continue;
                };
                let properties =
                    strings(&entries[CHARACTERISTIC], "Flags")
                        .iter()
                        .fold(0, |bits, s| {
                            bits | match s.as_str() {
                                "write-without-response" => Characteristic::WRITE_WITHOUT_RESPONSE,
                                "write" => Characteristic::WRITE,
                                "notify" => Characteristic::NOTIFY,
                                "indicate" => Characteristic::INDICATE,
                                _ => 0,
                            }
                        });
                characteristics.push(Characteristic {
                    uuid: id,
                    properties,
                });
                paths.entry((service, id)).or_insert_with(|| p.to_string());
            }
            services.push(DiscoveredService {
                uuid: service,
                characteristics,
            });
        }
        Self { services, paths }
    }

    pub fn path(&self, service: Uuid, characteristic: Uuid) -> Result<&str> {
        self.paths
            .get(&(service, characteristic))
            .map(String::as_str)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "GATT characteristic was not found"))
    }
}
