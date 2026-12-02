use super::linux_vhci_bluez::{BluezBus, BusResult, PERIPHERAL};
use crate::twins::*;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::{
    thread,
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, Proxy},
    fdo,
    zvariant::{ObjectPath, OwnedValue, Value},
};

const APP: &str = "/allblue/gatt";
const SERVICE: &str = "/allblue/gatt/service";
const ADV: &str = "/allblue/advertisement";
const GATT_MANAGER: &str = "org.bluez.GattManager1";
const BACKOFF: Duration = Duration::from_millis(200);
const CHAR: &str = "org.bluez.GattCharacteristic1";

pub enum GattPeripheral {
    Ivt(IvtFf00WithFf03Twin),
    Chunked(IvtFf00NoFf03Twin),
    Fsc(FscUartTwin),
    Custom(CustomFlow1000Twin),
}

impl GattPeripheral {
    fn layout(
        &self,
    ) -> (
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
    ) {
        match self {
            Self::Ivt(_) => (
                IVT_SERVICE_UUID,
                IVT_WRITE_UUID,
                IVT_NOTIFY_UUID,
                Some(IVT_FLOW_UUID),
            ),
            Self::Chunked(_) => (IVT_SERVICE_UUID, IVT_WRITE_UUID, IVT_NOTIFY_UUID, None),
            Self::Fsc(t) => (t.service_uuid(), t.write_uuid(), t.notify_uuid(), None),
            Self::Custom(t) => (
                t.service_uuid(),
                t.write_uuid(),
                t.notify_uuid(),
                Some(t.flow_uuid()),
            ),
        }
    }
    fn advertisement(&self) -> (u16, Vec<u8>) {
        let ad = match self {
            Self::Ivt(t) => t.advertisement(),
            Self::Chunked(t) => t.advertisement(),
            _ => return (DEFAULT_COMPANY_ID, vec![0xa1, 0x1b, 0, 0, 0, 1]),
        };
        // D-Bus carries the company identifier as the dictionary key.
        (ad.company_id, ad.manufacturer_data[2..].to_vec())
    }
    fn subscribe(&mut self, uuid: &str, on: bool) -> TwinResult<()> {
        let cccd = if on { CCCD_NOTIFY_ENABLE } else { CCCD_DISABLE };
        match self {
            Self::Ivt(t) => t.write_cccd(uuid, cccd),
            Self::Chunked(t) => t.write_cccd(uuid, cccd),
            Self::Fsc(t) => t.write_cccd(uuid, cccd),
            Self::Custom(t) => t.write_cccd(uuid, cccd),
        }
    }
    fn write(&mut self, uuid: &str, data: &[u8], mtu: Option<u16>) -> TwinResult<()> {
        match self {
            Self::Ivt(t) => t.write_ff02(data),
            Self::Chunked(t) => {
                if let Some(mtu) = mtu {
                    t.set_att_mtu(mtu)?;
                }
                t.write_ff02(data)
            }
            Self::Fsc(t) => {
                if let Some(mtu) = mtu {
                    t.negotiate_att_mtu(mtu)?;
                }
                t.write_characteristic(uuid, data)
            }
            Self::Custom(t) => {
                t.write_data(data)?;
                if t.peer_credits() == 0 {
                    t.emit_flow_update(4, t.current_mtu())?;
                }
                Ok(())
            }
        }
    }
    fn tick(&mut self) -> TwinResult<Vec<GattNotification>> {
        Ok(match self {
            Self::Ivt(t) => {
                t.advance_tick()?;
                t.drain_notifications()
            }
            Self::Chunked(t) => t.drain_notifications(),
            Self::Fsc(t) => t.drain_notifications(),
            Self::Custom(t) => t.drain_notifications(),
        })
    }
}

struct Service(&'static str);
#[zbus::interface(name = "org.bluez.GattService1")]
impl Service {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> &str {
        self.0
    }
    #[zbus(property)]
    fn primary(&self) -> bool {
        true
    }
}

fn dbus_error(e: impl std::fmt::Display) -> fdo::Error {
    fdo::Error::Failed(e.to_string())
}
struct Characteristic {
    uuid: &'static str,
    flags: Vec<&'static str>,
    twin: Arc<Mutex<GattPeripheral>>,
}
#[zbus::interface(name = "org.bluez.GattCharacteristic1")]
impl Characteristic {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> &str {
        self.uuid
    }
    #[zbus(property)]
    fn flags(&self) -> Vec<&str> {
        self.flags.clone()
    }
    #[zbus(property)]
    fn service(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str_unchecked(SERVICE)
    }
    #[zbus(property)]
    fn value(&self) -> Vec<u8> {
        Vec::new()
    }
    fn read_value(&self, _options: HashMap<String, OwnedValue>) -> fdo::Result<Vec<u8>> {
        let twin = self.twin.lock().map_err(dbus_error)?;
        if self.uuid != twin.layout().1 {
            return Err(fdo::Error::NotSupported(
                "Characteristic is not readable".into(),
            ));
        }
        let bytes = match &*twin {
            GattPeripheral::Ivt(t) => t.received_payload(),
            GattPeripheral::Chunked(t) => t.received_payload(),
            GattPeripheral::Fsc(t) => t.received_payload(),
            GattPeripheral::Custom(t) => t.received_payload(),
        };
        Ok(bytes.to_vec())
    }
    fn write_value(&self, bytes: Vec<u8>, options: HashMap<String, OwnedValue>) -> fdo::Result<()> {
        let mtu = options.get("mtu").and_then(|v| u16::try_from(v).ok());
        self.twin
            .lock()
            .map_err(dbus_error)?
            .write(self.uuid, &bytes, mtu)
            .map_err(dbus_error)
    }
    fn start_notify(&self) -> fdo::Result<()> {
        self.twin
            .lock()
            .map_err(dbus_error)?
            .subscribe(self.uuid, true)
            .map_err(dbus_error)
    }
    fn stop_notify(&self) -> fdo::Result<()> {
        self.twin
            .lock()
            .map_err(dbus_error)?
            .subscribe(self.uuid, false)
            .map_err(dbus_error)
    }
}

struct Advertisement {
    service: &'static str,
    company: u16,
    data: Vec<u8>,
}
#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Advertisement {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "peripheral"
    }
    #[zbus(property, name = "ServiceUUIDs")]
    fn service_uuids(&self) -> Vec<&str> {
        vec![self.service]
    }
    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, Value<'_>> {
        HashMap::from([(self.company, Value::from(self.data.clone()))])
    }
    fn release(&self) {}
}

type CharacteristicPaths = HashMap<&'static str, String>;

fn export_objects(
    bus: &BluezBus,
    twin: &Arc<Mutex<GattPeripheral>>,
) -> BusResult<(Connection, CharacteristicPaths)> {
    let guard = twin.lock().map_err(|_| "GATT lock poisoned")?;
    let (service, write, notify, flow) = guard.layout();
    let (company, data) = guard.advertisement();
    drop(guard);

    // serve_at starts method dispatch before the socket reader can receive a call.
    let mut builder = bus.client_builder()?.serve_at(SERVICE, Service(service))?;
    let mut chars = vec![(write, vec!["read", "write", "write-without-response"])];
    if write == notify {
        chars[0].1.push("notify");
    } else {
        chars.push((notify, vec!["notify"]));
    }
    if let Some(flow) = flow {
        chars.push((flow, vec!["notify"]));
    }
    let mut paths = HashMap::new();
    for (i, (uuid, flags)) in chars.into_iter().enumerate() {
        let path = format!("{SERVICE}/char{i}");
        builder = builder.serve_at(
            path.clone(),
            Characteristic {
                uuid,
                flags,
                twin: twin.clone(),
            },
        )?;
        paths.insert(uuid, path);
    }
    let conn = builder
        .serve_at(APP, fdo::ObjectManager)?
        .serve_at(
            ADV,
            Advertisement {
                service,
                company,
                data,
            },
        )?
        .build()?;
    Ok((conn, paths))
}

fn managed_objects(conn: &Connection, name: &str, path: &str) -> zbus::Result<fdo::ManagedObjects> {
    Proxy::new(conn, name, path, "org.freedesktop.DBus.ObjectManager")?
        .call("GetManagedObjects", &())
}

fn wait_for_gatt_manager(conn: &Connection) -> BusResult<()> {
    let peripheral = ObjectPath::try_from(PERIPHERAL)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if managed_objects(conn, "org.bluez", "/")?
            .get(&peripheral)
            .is_some_and(|interfaces| interfaces.contains_key(GATT_MANAGER))
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("{GATT_MANAGER} did not appear on {PERIPHERAL}").into());
        }
        thread::sleep(BACKOFF);
    }
}

fn transient_registration_error(error: &zbus::Error) -> bool {
    let zbus::Error::MethodError(name, detail, _) = error else {
        return false;
    };
    matches!(
        name.as_str(),
        "org.bluez.Error.InProgress" | "org.bluez.Error.NotReady"
    ) || (name.as_str() == "org.bluez.Error.Failed"
        && detail.as_deref() == Some("No object received"))
}

fn register_application(conn: &Connection) -> zbus::Result<()> {
    let manager = Proxy::new(conn, "org.bluez", PERIPHERAL, GATT_MANAGER)?;
    let args = (
        ObjectPath::try_from(APP)?,
        HashMap::<String, Value<'_>>::new(),
    );
    let mut retries = 4;
    loop {
        match manager.call("RegisterApplication", &args) {
            Err(error) if retries > 0 && transient_registration_error(&error) => {
                retries -= 1;
                thread::sleep(BACKOFF);
            }
            result => return result,
        }
    }
}

pub struct GattApplication {
    twin: Arc<Mutex<GattPeripheral>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<BusResult<()>>>,
    // Closing this private connection unregisters all three object interfaces.
    connection: Connection,
}
impl GattApplication {
    pub fn register(bus: &BluezBus, twin: GattPeripheral) -> BusResult<Self> {
        let app = Self::export(bus, twin)?;
        wait_for_gatt_manager(bus.connection()?)?;
        register_application(&app.connection)?;
        Ok(app)
    }

    fn export(bus: &BluezBus, twin: GattPeripheral) -> BusResult<Self> {
        let twin = Arc::new(Mutex::new(twin));
        let (conn, paths) = export_objects(bus, &twin)?;
        let observer = bus.connection()?;
        let name = conn.unique_name().ok_or("missing GATT bus name")?;
        let objects = managed_objects(observer, name.as_str(), APP)?;
        for (path, interface) in std::iter::once((SERVICE, "org.bluez.GattService1"))
            .chain(paths.values().map(|path| (path.as_str(), CHAR)))
        {
            if !objects
                .get(&ObjectPath::try_from(path)?)
                .is_some_and(|interfaces| interfaces.contains_key(interface))
            {
                return Err(format!("missing exported {interface} at {path}").into());
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let state = twin.clone();
        let sender = conn.clone();
        let worker = thread::Builder::new()
            .name("gatt-notify".into())
            .spawn(move || {
                while !stopping.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                    let updates = state.lock().map_err(|_| "GATT lock poisoned")?.tick()?;
                    for update in updates {
                        let path = paths
                            .get(update.characteristic_uuid)
                            .ok_or("unknown notification UUID")?;
                        let changed = HashMap::from([("Value", Value::from(update.payload))]);
                        sender.emit_signal(
                            None::<&str>,
                            path.as_str(),
                            "org.freedesktop.DBus.Properties",
                            "PropertiesChanged",
                            &(CHAR, changed, Vec::<String>::new()),
                        )?;
                    }
                }
                Ok(())
            })?;
        Ok(Self {
            twin,
            stop,
            worker: Some(worker),
            connection: conn,
        })
    }
    pub fn advertise(&self) -> BusResult<()> {
        let options = HashMap::<String, Value<'_>>::new();
        Proxy::new(
            &self.connection,
            "org.bluez",
            PERIPHERAL,
            "org.bluez.LEAdvertisingManager1",
        )?
        .call::<_, _, ()>(
            "RegisterAdvertisement",
            &(ObjectPath::try_from(ADV)?, options),
        )?;
        Ok(())
    }
    pub fn inspect<R>(&self, inspect: impl FnOnce(&GattPeripheral) -> R) -> BusResult<R> {
        let guard = self.twin.lock().map_err(|_| "GATT lock poisoned")?;
        Ok(inspect(&guard))
    }
}
impl Drop for GattApplication {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.connection.clone().close();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consecutive_private_buses_serve_the_full_gatt_tree() -> BusResult<()> {
        if std::process::Command::new("dbus-daemon")
            .arg("--version")
            .output()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(());
        }
        for _ in 0..6 {
            let bus = BluezBus::private_bus()?;
            let twin = GattPeripheral::Ivt(IvtFf00WithFf03Twin::new(Default::default()));
            let app = GattApplication::export(&bus, twin)?;
            let name = app
                .connection
                .unique_name()
                .ok_or("missing private bus name")?;
            let objects = managed_objects(bus.connection()?, name.as_str(), APP)?;
            assert_eq!(objects.len(), 4);
            for (i, uuid) in [IVT_WRITE_UUID, IVT_NOTIFY_UUID, IVT_FLOW_UUID]
                .into_iter()
                .enumerate()
            {
                let path = ObjectPath::try_from(format!("{SERVICE}/char{i}"))?;
                let props = objects
                    .get(&path)
                    .and_then(|o| o.get(CHAR))
                    .ok_or("missing exported characteristic")?;
                assert_eq!(
                    props.get("UUID").and_then(|v| <&str>::try_from(v).ok()),
                    Some(uuid)
                );
                let service: zbus::zvariant::OwnedObjectPath = props
                    .get("Service")
                    .ok_or("service missing")?
                    .try_clone()?
                    .try_into()?;
                assert_eq!(service.as_str(), SERVICE);
            }
        }
        Ok(())
    }
}
