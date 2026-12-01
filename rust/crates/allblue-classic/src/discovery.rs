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
            name: device.name,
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
    fn found(&self, device: ClassicDevice);
    fn report_error(&self, error: Error);
}

struct FilteredScan(Arc<dyn DiscoverySink>, Option<DeviceFilter>);
impl ScanSink for FilteredScan {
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
    DeviceWatcher::open(256, None, |sink| {
        let sink = Arc::new(FilteredScan(sink, filter));
        for device in backend.devices()? {
            sink.found(device);
        }
        backend.start_scan(sink)
    })
}

#[cfg(target_os = "linux")]
pub(crate) mod bluez {
    use super::*;
    use allblue_core::DiscoveryBackend;
    use allblue_pal::unix::WakePipe;
    use dbus::{
        arg::{prop_cast, PropMap, Variant},
        blocking::{
            stdintf::org_freedesktop_dbus::{
                ObjectManager, ObjectManagerInterfacesAdded, Properties,
                PropertiesPropertiesChanged,
            },
            Connection,
        },
        channel::{BusType, Channel},
        message::SignalArgs,
        Path,
    };
    use std::{collections::HashMap, thread, time::Duration};

    const BLUEZ: &str = "org.bluez";
    const ADAPTER: &str = "org.bluez.Adapter1";
    const DEVICE: &str = "org.bluez.Device1";
    const TIMEOUT: Duration = Duration::from_secs(5);
    fn bus_error(e: dbus::Error) -> Error {
        Error::new(ErrorCode::Io, e.to_string())
    }

    fn device(p: &PropMap) -> Option<ClassicDevice> {
        // BlueZ provides Class for BR/EDR devices. LE-only peers carry Appearance instead.
        p.get("Class")?;
        let uuids = p
            .get("UUIDs")
            .and_then(|v| v.0.as_iter())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let mut spp_uuids: Vec<_> = uuids
            .into_iter()
            .filter(|s| {
                let Ok(uuid) = s.parse::<crate::Uuid>() else {
                    return false;
                };
                // Include SPP and vendor-defined services. Other assigned service classes
                // (audio, HID, etc.) are not evidence of a serial port.
                uuid == crate::SPP_STANDARD_UUID
                    || uuid.as_bytes()[4..] != crate::SPP_STANDARD_UUID.as_bytes()[4..]
            })
            .collect();
        spp_uuids.sort_by_key(|s| !s.eq_ignore_ascii_case(&crate::SPP_STANDARD_UUID.to_string()));
        Some(ClassicDevice {
            id: prop_cast::<String>(p, "Address")?.clone(),
            name: prop_cast::<String>(p, "Alias")
                .or_else(|| prop_cast(p, "Name"))
                .cloned(),
            detail: ClassicDetail {
                paired: prop_cast::<bool>(p, "Paired").copied().unwrap_or(false),
                rssi: prop_cast::<i16>(p, "RSSI").copied(),
                spp_uuids,
                mfi_protocols: vec![],
            },
        })
    }

    pub(crate) fn devices() -> Result<Vec<ClassicDevice>> {
        let bus = Connection::new_system().map_err(bus_error)?;
        let objects = bus
            .with_proxy(BLUEZ, "/", TIMEOUT)
            .get_managed_objects()
            .map_err(bus_error)?;
        Ok(objects
            .values()
            .filter_map(|ifaces| device(ifaces.get(DEVICE)?))
            .filter(|d| d.detail.paired || !d.detail.spp_uuids.is_empty())
            .collect())
    }

    struct Scan(Arc<WakePipe>);
    impl DiscoveryBackend for Scan {
        fn stop(&self) {
            let _ = self.0.wake();
        }
    }

    pub(crate) fn start_scan(sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let mut channel = Channel::get_private(BusType::System).map_err(bus_error)?;
        channel.set_watch_enabled(true);
        let bus = Connection::from(channel);
        let found = sink.clone();
        let added = ObjectManagerInterfacesAdded::match_rule(None, None).with_sender(BLUEZ);
        bus.add_match(added, move |msg: ObjectManagerInterfacesAdded, _, _| {
            if let Some(device) = msg.interfaces.get(DEVICE).and_then(device) {
                found.found(device);
            }
            true
        })
        .map_err(bus_error)?;
        let found = sink.clone();
        let changed = PropertiesPropertiesChanged::match_rule(None, None).with_sender(BLUEZ);
        bus.add_match(
            changed,
            move |change: PropertiesPropertiesChanged, bus, msg| {
                if change.interface_name == DEVICE {
                    if let Some(path) = msg.path() {
                        let proxy = bus.with_proxy(BLUEZ, path, TIMEOUT);
                        if let Ok(p) = proxy.get_all(DEVICE) {
                            if let Some(device) = device(&p) {
                                found.found(device);
                            }
                        }
                    }
                }
                true
            },
        )
        .map_err(bus_error)?;
        let objects = bus
            .with_proxy(BLUEZ, "/", TIMEOUT)
            .get_managed_objects()
            .map_err(bus_error)?;
        let mut adapters: Vec<Path<'static>> = vec![];
        for (path, ifaces) in objects {
            if ifaces
                .get(ADAPTER)
                .and_then(|p| prop_cast::<bool>(p, "Powered"))
                != Some(&true)
            {
                continue;
            }
            let proxy = bus.with_proxy(BLUEZ, &path, TIMEOUT);
            let filter = HashMap::from([("Transport", Variant("bredr"))]);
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
        thread::Builder::new()
            .name("classic-inquiry".into())
            .spawn(move || {
                if let Err(e) = crate::backend::linux_bluez::process_bus(&bus, &stop) {
                    sink.report_error(e);
                }
                for adapter in adapters {
                    let proxy = bus.with_proxy(BLUEZ, adapter, TIMEOUT);
                    let _: std::result::Result<(), _> =
                        proxy.method_call(ADAPTER, "StopDiscovery", ());
                }
            })
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Box::new(Scan(wake)))
    }
}
