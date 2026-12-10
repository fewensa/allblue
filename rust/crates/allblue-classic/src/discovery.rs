#![forbid(unsafe_code)]

use crate::{ClassicBackend, ClassicEndpoint};
use allblue_core::{
    ALLBlueDevice, ClassicDetail, DeviceDetail, DeviceWatcher, DiscoverySink, Error, ErrorCode,
    Result, Transport,
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ClassicDevice {
    pub id: String,
    pub name: Option<String>,
    pub detail: ClassicDetail,
}

impl From<ClassicDevice> for ALLBlueDevice {
    fn from(device: ClassicDevice) -> Self {
        Self {
            id: device.id,
            name: device.name.and_then(allblue_core::sanitize_device_text),
            transport: Transport::Classic,
            detail: DeviceDetail::Classic(device.detail),
        }
    }
}

pub trait ClassicDeviceExt {
    fn to_endpoint(&self) -> Result<ClassicEndpoint>;
}

impl ClassicDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<ClassicEndpoint> {
        let (Transport::Classic, DeviceDetail::Classic(detail)) = (self.transport, &self.detail)
        else {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Expected a Classic device",
            ));
        };
        let mut endpoint = ClassicEndpoint::new(&self.id);
        if let Some(uuid) = detail.spp_uuids.first() {
            endpoint.spp_uuid = uuid.parse().map_err(|_| {
                Error::new(ErrorCode::InvalidArg, "Invalid advertised service UUID")
            })?;
        }
        endpoint.mfi_protocol = detail.mfi_protocols.first().cloned();
        Ok(endpoint)
    }
}

pub type DeviceFilter = Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>;

pub fn devices(
    backend: &dyn ClassicBackend,
    filter: Option<DeviceFilter>,
) -> Result<Vec<ALLBlueDevice>> {
    Ok(backend
        .devices()?
        .into_iter()
        .map(ALLBlueDevice::from)
        .filter(|device| filter.as_ref().is_none_or(|f| f(device)))
        .collect())
}

pub trait ScanSink: Send + Sync {
    fn complete(&self) {}
    fn found(&self, device: ClassicDevice);
    fn report_error(&self, error: Error);
}

struct FilteredScan(Arc<dyn DiscoverySink>, Option<DeviceFilter>);
impl ScanSink for FilteredScan {
    fn complete(&self) {
        self.0.complete();
    }
    fn found(&self, device: ClassicDevice) {
        let device = device.into();
        if self.1.as_ref().is_none_or(|f| f(&device)) {
            self.0.push_device(device);
        }
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}

pub fn discover(
    backend: &dyn ClassicBackend,
    filter: Option<DeviceFilter>,
) -> Result<DeviceWatcher> {
    discover_with_options(backend, filter, Default::default())
}

#[derive(Clone, Copy, Debug)]
pub struct ClassicDiscoveryOptions {
    /// Include the pre-scan device snapshot. Windows returns `Unsupported`
    /// when false because inquiry results lack verified live-only provenance.
    pub include_cached: bool,
}
impl Default for ClassicDiscoveryOptions {
    fn default() -> Self {
        Self {
            include_cached: true,
        }
    }
}

pub fn discover_with_options(
    backend: &dyn ClassicBackend,
    filter: Option<DeviceFilter>,
    options: ClassicDiscoveryOptions,
) -> Result<DeviceWatcher> {
    DeviceWatcher::open(256, None, |sink| {
        let sink = Arc::new(FilteredScan(sink, filter));
        if options.include_cached {
            for device in backend.devices()? {
                sink.found(device);
            }
        }
        backend.start_scan_with_options(sink, options)
    })
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub(crate) mod bluez {
    use super::*;
    use allblue_core::DiscoveryBackend;
    use allblue_pal::{
        bluez::{
            snapshot::{Interfaces, Properties as Props, Snapshot},
            Property,
        },
        unix::WakePipe,
    };
    use dbus::{
        arg::Variant,
        blocking::SyncConnection as Connection,
        channel::{BusType, Channel},
        Path,
    };
    use std::time::Duration;

    const BLUEZ: &str = "org.bluez";
    const ADAPTER: &str = "org.bluez.Adapter1";
    const DEVICE: &str = "org.bluez.Device1";
    const TIMEOUT: Duration = Duration::from_secs(5);
    fn bus_error(e: dbus::Error) -> Error {
        Error::new(ErrorCode::Io, e.to_string())
    }

    fn device(p: &Props) -> Option<ClassicDevice> {
        // BlueZ provides Class for BR/EDR devices. LE-only peers carry Appearance instead.
        let class = match p.get("Class") {
            Some(Property::Uint32(class)) => Some(*class),
            _ => None,
        };
        let mut spp = false;
        let mut spp_uuids = Vec::new();
        for text in p
            .get("UUIDs")
            .and_then(Property::strings)
            .unwrap_or_default()
        {
            let uuid = match text.len() {
                4 | 8 if text.bytes().all(|c| c.is_ascii_hexdigit()) => {
                    u32::from_str_radix(text, 16).ok().map(|n| {
                        crate::Uuid::from_u128(
                            (u128::from(n) << 96) | 0x0000_1000_8000_0080_5f9b_34fb,
                        )
                    })
                }
                _ => text.parse().ok(),
            };
            if let Some(uuid) = uuid {
                if uuid == crate::SPP_STANDARD_UUID {
                    spp = true;
                    spp_uuids.insert(0, uuid.to_string());
                } else {
                    spp_uuids.push(uuid.to_string());
                }
            }
        }
        if class.is_none() && !spp {
            return None;
        }
        Some(ClassicDevice {
            id: p.get("Address")?.text()?.to_owned(),
            name: p
                .get("Alias")
                .and_then(Property::text)
                .and_then(allblue_core::device_text)
                .or_else(|| p.get("Name")?.text().and_then(allblue_core::device_text))
                .map(str::to_owned),
            detail: ClassicDetail {
                class_of_device: class,
                paired: p.get("Paired").and_then(Property::flag).unwrap_or(false),
                rssi: p.get("RSSI").and_then(Property::rssi),
                spp_uuids,
                mfi_protocols: vec![],
            },
        })
    }

    #[cfg(test)]
    #[test]
    fn class_only_peer_is_discoverable() {
        let props: Props = [
            (
                "Address".into(),
                Property::String("01:23:45:67:89:AB".into()),
            ),
            ("Class".into(), Property::Uint32(0x240404)),
        ]
        .into_iter()
        .collect();
        let detail = device(&props).map(|peer| peer.detail);
        assert_eq!(detail.and_then(|d| d.class_of_device), Some(0x240404));
    }

    #[cfg(test)]
    #[test]
    fn assigned_classic_services_are_preserved_with_spp_first() {
        let props: Props = [
            ("Address".into(), Property::String("peer".into())),
            (
                "UUIDs".into(),
                Property::Strings(
                    [
                        "110b",
                        "12345678",
                        "00001101-0000-1000-8000-00805f9b34fb",
                        "invalid",
                    ]
                    .map(String::from)
                    .to_vec(),
                ),
            ),
        ]
        .into_iter()
        .collect();
        assert!(device(&props).is_some_and(|p| p.detail.class_of_device.is_none()));
        let services = device(&props)
            .map(|p| p.detail.spp_uuids)
            .unwrap_or_default();
        assert_eq!(
            services,
            [
                "00001101-0000-1000-8000-00805f9b34fb",
                "0000110b-0000-1000-8000-00805f9b34fb",
                "12345678-0000-1000-8000-00805f9b34fb"
            ]
        );
    }

    pub(crate) fn devices() -> Result<Vec<ClassicDevice>> {
        let bus = Connection::new_system().map_err(bus_error)?;
        let (Snapshot(objects),): (Snapshot,) = allblue_pal::bluez::request(
            &bus,
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            &(),
            TIMEOUT,
        )
        .and_then(|reply| reply.read_all())
        .map_err(bus_error)?;
        Ok(objects
            .values()
            .filter_map(|ifaces| device(ifaces.get(DEVICE)?))
            .collect())
    }

    struct Scan(Arc<WakePipe>);
    impl DiscoveryBackend for Scan {
        fn stop(&self) {
            let _ = self.0.wake();
        }
    }

    fn inquiry_ended(msg: &dbus::Message, owner: &str) -> bool {
        msg.msg_type() == dbus::MessageType::Signal
            && msg.sender().as_deref() == Some(owner)
            && msg.interface().as_deref() == Some("org.freedesktop.DBus.Properties")
            && msg.member().as_deref() == Some("PropertiesChanged")
            && msg.read2::<String, Props>().is_ok_and(|(iface, props)| {
                iface == ADAPTER && props.get("Discovering").and_then(Property::flag) == Some(false)
            })
    }

    fn sighting(bus: &Connection, msg: dbus::Message, owner: &str) -> Option<ClassicDevice> {
        if msg.msg_type() != dbus::MessageType::Signal || msg.sender().as_deref() != Some(owner) {
            return None;
        }
        match (msg.interface().as_deref(), msg.member().as_deref()) {
            (Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesAdded")) => {
                let (_, interfaces) = msg.read2::<Path, Interfaces>().ok()?;
                device(interfaces.get(DEVICE)?)
            }
            (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                if msg.get1::<&str>()? != DEVICE {
                    return None;
                }
                let reply = allblue_pal::bluez::request(
                    bus,
                    &msg.path()?,
                    "org.freedesktop.DBus.Properties",
                    "GetAll",
                    &(DEVICE,),
                    TIMEOUT,
                )
                .ok()?;
                device(&reply.read1::<Props>().ok()?)
            }
            _ => None,
        }
    }

    pub(crate) fn start_scan(sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let mut channel = Channel::get_private(BusType::System).map_err(bus_error)?;
        channel.set_watch_enabled(true);
        let bus = Connection::from(channel);
        let daemon = bus.with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", TIMEOUT);
        let (owner,): (String,) = daemon
            .method_call("org.freedesktop.DBus", "GetNameOwner", (BLUEZ,))
            .map_err(bus_error)?;
        for rule in [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
        ] {
            bus.add_match_no_cb(rule).map_err(bus_error)?;
        }
        let (Snapshot(objects),): (Snapshot,) = allblue_pal::bluez::request(
            &bus,
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            &(),
            TIMEOUT,
        )
        .and_then(|reply| reply.read_all())
        .map_err(bus_error)?;
        let mut adapters = Vec::new();
        for (path, ifaces) in objects {
            if ifaces.get(ADAPTER).and_then(|p| p.get("Powered")?.flag()) != Some(true) {
                continue;
            }
            let proxy = bus.with_proxy(BLUEZ, path.as_str(), TIMEOUT);
            let filter = [("Transport", Variant("bredr"))];
            let filter = dbus::arg::Dict::new(filter);
            proxy
                .method_call::<(), _, _, _>(ADAPTER, "SetDiscoveryFilter", (filter,))
                .map_err(bus_error)?;
            proxy
                .method_call::<(), _, _, _>(ADAPTER, "StartDiscovery", ())
                .map_err(bus_error)?;
            adapters.push(path);
        }
        // Dropping this private bus also releases all sessions on partial startup failure.
        if adapters.is_empty() {
            return Err(Error::new(
                ErrorCode::NotFound,
                "No powered Bluetooth adapter",
            ));
        }
        let wake = Arc::new(WakePipe::new().map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?);
        let stop = wake.clone();
        allblue_core::spawn_worker(
            Some("classic-inquiry"),
            Box::new(move || {
                if let Err(e) = crate::backend::linux_bluez::process_bus(&bus, &stop, |msg| {
                    if inquiry_ended(&msg, &owner) {
                        adapters.retain(|a| msg.path().as_deref() != Some(a.as_str()));
                        if adapters.is_empty() {
                            sink.complete();
                            let _ = stop.wake();
                        }
                    } else if let Some(peer) = sighting(&bus, msg, &owner) {
                        sink.found(peer);
                    }
                }) {
                    sink.report_error(e);
                }
                for adapter in adapters {
                    let proxy = bus.with_proxy(BLUEZ, adapter.as_str(), TIMEOUT);
                    let _: std::result::Result<(), _> =
                        proxy.method_call(ADAPTER, "StopDiscovery", ());
                }
            }),
        )
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Box::new(Scan(wake)))
    }
}
