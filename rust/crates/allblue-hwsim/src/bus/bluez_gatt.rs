use super::linux_vhci_bluez::{BluezBus, BusResult, PERIPHERAL};
use crate::twins::*;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::{thread, time::Duration};
use zbus::{
    blocking::{connection::Builder, Connection, Proxy},
    fdo,
    zvariant::{ObjectPath, OwnedValue, Value},
};

const APP: &str = "/allblue/gatt";
const SERVICE: &str = "/allblue/gatt/service";
const ADV: &str = "/allblue/advertisement";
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

fn export_objects(
    conn: &Connection,
    twin: &Arc<Mutex<GattPeripheral>>,
) -> BusResult<HashMap<&'static str, String>> {
    let guard = twin.lock().map_err(|_| "GATT lock poisoned")?;
    let (service, write, notify, flow) = guard.layout();
    let (company, data) = guard.advertisement();
    drop(guard);

    let objects = conn.object_server();
    objects.at(SERVICE, Service(service))?;
    let mut chars = vec![(write, vec!["write", "write-without-response"])];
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
        objects.at(
            path.as_str(),
            Characteristic {
                uuid,
                flags,
                twin: twin.clone(),
            },
        )?;
        paths.insert(uuid, path);
    }
    objects.at(APP, fdo::ObjectManager)?;
    objects.at(
        ADV,
        Advertisement {
            service,
            company,
            data,
        },
    )?;
    drop(objects);
    Ok(paths)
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
        let conn = Builder::address(bus.address())?.build()?;
        let twin = Arc::new(Mutex::new(twin));
        let paths = export_objects(&conn, &twin)?;
        let options = HashMap::<String, Value<'_>>::new();
        Proxy::new(&conn, "org.bluez", PERIPHERAL, "org.bluez.GattManager1")?.call::<_, _, ()>(
            "RegisterApplication",
            &(ObjectPath::try_from(APP)?, &options),
        )?;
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
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_dbus_exports_characteristics_under_the_service() -> BusResult<()> {
        if std::process::Command::new("dbus-daemon")
            .arg("--version")
            .output()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(());
        }
        let bus = BluezBus::private_bus()?;
        let server = bus.connection()?;
        let client = Builder::address(bus.address())?.build()?;
        let twin = Arc::new(Mutex::new(GattPeripheral::Ivt(IvtFf00WithFf03Twin::new(
            Default::default(),
        ))));
        let paths = export_objects(server, &twin)?;
        let name = server.unique_name().ok_or("missing private bus name")?;
        let objects: fdo::ManagedObjects = Proxy::new(
            &client,
            name.as_str(),
            APP,
            "org.freedesktop.DBus.ObjectManager",
        )?
        .call("GetManagedObjects", &())?;
        assert_eq!(objects.len(), 4);
        for (uuid, path) in paths {
            let props = objects
                .get(&ObjectPath::try_from(path.as_str())?)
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
        Ok(())
    }
}
