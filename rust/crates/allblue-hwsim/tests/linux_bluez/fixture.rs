use allblue_ble::backend::LinuxBluezBackend;
use rustix::net::{socketpair, AddressFamily, SocketFlags, SocketType};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use zbus::{
    blocking::{connection::Builder, Connection},
    fdo,
    zvariant::{OwnedValue, Value},
};

pub const ADAPTER: &str = "/org/bluez/hci0";
pub const DEVICE: &str = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF";
pub const SERVICE: &str = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF/service0001";
pub const CHARACTERISTIC: &str = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF/service0001/char0002";
pub const ADDRESS: &str = "AA:BB:CC:DD:EE:FF";
pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct Record {
    pub classic: AtomicBool,
    pub powered: AtomicBool,
    pub resolved: AtomicBool,
    pub connected: AtomicBool,
    pub scanning: AtomicBool,
    pub advertise_on_start: AtomicBool,
    pub disconnects: AtomicUsize,
    pub stops: AtomicUsize,
    pub acquire_writes: AtomicUsize,
    pub writes: Mutex<Vec<(String, Vec<u8>)>>,
    pub packet_log: Mutex<Option<std::fs::File>>,
    pub notify: Mutex<Option<OwnedFd>>,
    pub write: Mutex<Option<OwnedFd>>,
    pub write_client: Mutex<Option<OwnedFd>>,
}

struct Adapter(Arc<Record>);

#[zbus::interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.0.powered.load(Ordering::Acquire)
    }
    fn set_discovery_filter(&self, options: HashMap<String, OwnedValue>) -> fdo::Result<()> {
        if self.0.classic.load(Ordering::Acquire)
            && options
                .get("Transport")
                .and_then(|v| <&str>::try_from(v).ok())
                == Some("bredr")
        {
            return Ok(());
        }
        if options
            .get("Transport")
            .and_then(|v| <&str>::try_from(v).ok())
            != Some("le")
            || options
                .get("DuplicateData")
                .and_then(|v| bool::try_from(v).ok())
                != Some(true)
        {
            return Err(fdo::Error::InvalidArgs("Invalid discovery filter".into()));
        }
        Ok(())
    }
    async fn start_discovery(&self, #[zbus(connection)] bus: &zbus::Connection) -> fdo::Result<()> {
        self.0.scanning.store(true, Ordering::Release);
        if self.0.advertise_on_start.load(Ordering::Acquire) {
            bus.emit_signal(
                None::<&str>,
                DEVICE,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.bluez.Device1",
                    HashMap::from([("RSSI", Value::from(-57i16))]),
                    Vec::<String>::new(),
                ),
            )
            .await?;
        }
        Ok(())
    }
    fn stop_discovery(&self) {
        self.0.scanning.store(false, Ordering::Release);
    }
}

pub struct Device(pub Arc<Record>);
#[zbus::interface(name = "org.bluez.Device1")]
impl Device {
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.0.connected.load(Ordering::Acquire)
    }
    #[zbus(property)]
    fn services_resolved(&self) -> bool {
        self.0.resolved.load(Ordering::Acquire)
    }
    #[zbus(property)]
    fn address(&self) -> &str {
        ADDRESS
    }
    #[zbus(property)]
    fn alias(&self) -> &str {
        "Sample device"
    }
    #[zbus(property)]
    fn name(&self) -> &str {
        "Broadcast name"
    }
    #[zbus(property, name = "TxPower")]
    fn tx_power(&self) -> i16 {
        -12
    }
    #[zbus(property, name = "RSSI")]
    fn rssi(&self) -> i16 {
        -57
    }
    #[zbus(property, name = "UUIDs")]
    fn uuids(&self) -> Vec<String> {
        vec![if self.0.classic.load(Ordering::Acquire) {
            "1101"
        } else {
            "ff00"
        }
        .into()]
    }
    #[zbus(property)]
    fn service_data(&self) -> HashMap<String, Value<'_>> {
        HashMap::from([("180f".into(), Value::from(vec![0u8, 100]))])
    }
    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, Value<'_>> {
        HashMap::from([(42, Value::from(vec![1u8, 2, 3]))])
    }
    fn connect(&self) {
        self.0.connected.store(true, Ordering::Release);
    }
    fn disconnect(&self) {
        self.0.connected.store(false, Ordering::Release);
        self.0.disconnects.fetch_add(1, Ordering::Relaxed);
    }
}

struct Service;
#[zbus::interface(name = "org.bluez.GattService1")]
impl Service {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> &str {
        "ff00"
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum BluezError {
    NotSupported(String),
    Failed(String),
    #[zbus(error)]
    Bus(zbus::Error),
}

struct Characteristic {
    state: Arc<Record>,
    uuid: &'static str,
    acquired: bool,
}
impl Characteristic {
    fn socket(
        &self,
        peer: &Mutex<Option<OwnedFd>>,
    ) -> Result<(zbus::zvariant::OwnedFd, u16), BluezError> {
        if !self.acquired {
            return Err(BluezError::NotSupported("Socket not supported".into()));
        }
        let (client, server) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )
        .map_err(|e| BluezError::Failed(e.to_string()))?;
        *peer.lock().unwrap_or_else(|e| e.into_inner()) = Some(server);
        Ok((client.into(), 185))
    }
}

#[zbus::interface(name = "org.bluez.GattCharacteristic1")]
impl Characteristic {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> &str {
        self.uuid
    }
    #[zbus(property)]
    fn flags(&self) -> Vec<&str> {
        vec![
            "write",
            "write-without-response",
            "notify",
            "indicate",
            "read",
        ]
    }
    fn acquire_write(
        &self,
        _options: HashMap<String, OwnedValue>,
    ) -> Result<(zbus::zvariant::OwnedFd, u16), BluezError> {
        self.state.acquire_writes.fetch_add(1, Ordering::Relaxed);
        let (fd, mtu) = self.socket(&self.state.write)?;
        let client: OwnedFd = fd.into();
        let duplicate = client
            .try_clone()
            .map_err(|e| BluezError::Failed(e.to_string()))?;
        *self
            .state
            .write_client
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(duplicate);
        Ok((client.into(), mtu))
    }
    fn acquire_notify(
        &self,
        _options: HashMap<String, OwnedValue>,
    ) -> Result<(zbus::zvariant::OwnedFd, u16), BluezError> {
        self.socket(&self.state.notify)
    }
    async fn start_notify(
        &self,
        #[zbus(connection)] bus: &zbus::Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> fdo::Result<()> {
        let path = header
            .path()
            .ok_or_else(|| fdo::Error::InvalidArgs("Missing path".into()))?;
        let changed = HashMap::from([("Value", Value::from(vec![1u8, 7]))]);
        bus.emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(
                "org.bluez.GattCharacteristic1",
                changed,
                Vec::<String>::new(),
            ),
        )
        .await?;
        Ok(())
    }
    fn stop_notify(&self) {
        self.state.stops.fetch_add(1, Ordering::Relaxed);
    }
    fn read_value(&self, _options: HashMap<String, OwnedValue>) -> Vec<u8> {
        vec![1, 2, 3]
    }
    fn write_value(&self, bytes: Vec<u8>, options: HashMap<String, OwnedValue>) -> fdo::Result<()> {
        let mode = options
            .get("type")
            .and_then(|v| <&str>::try_from(v).ok())
            .ok_or_else(|| fdo::Error::InvalidArgs("Missing write type".into()))?;
        if let Some(log) = self
            .state
            .packet_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            for byte in &bytes {
                write!(log, "{byte:02x}").map_err(|e| fdo::Error::Failed(e.to_string()))?;
            }
            writeln!(log).map_err(|e| fdo::Error::Failed(e.to_string()))?;
        }
        self.state
            .writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((mode.to_owned(), bytes));
        Ok(())
    }
}

pub(super) struct Daemon(Child);
impl Daemon {
    pub(super) fn start(address: Option<&str>) -> TestResult<(Self, String)> {
        let mut command = Command::new("dbus-daemon");
        command.args(["--session", "--nofork", "--print-address=1"]);
        if let Some(address) = address {
            command.arg(format!("--address={address}"));
        }
        let mut daemon = Self(command.stdout(Stdio::piped()).spawn()?);
        let mut address = String::new();
        BufReader::new(daemon.0.stdout.take().ok_or("Missing bus output")?)
            .read_line(&mut address)?;
        Ok((daemon, address.trim().to_owned()))
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Fixture {
    pub bus: Connection,
    pub address: String,
    pub backend: LinuxBluezBackend,
    pub state: Arc<Record>,
    _daemon: Daemon,
}

impl Fixture {
    pub fn new(acquired: bool) -> TestResult<Self> {
        let (daemon, address) = Daemon::start(None)?;
        let address = address.as_str();
        let state = Arc::new(Record::default());
        state.powered.store(true, Ordering::Release);
        state.resolved.store(true, Ordering::Release);
        let bus = Builder::address(address)?
            .name("org.bluez")?
            .serve_at(ADAPTER, Adapter(state.clone()))?
            .serve_at(DEVICE, Device(state.clone()))?
            .serve_at(SERVICE, Service)?
            .serve_at(
                CHARACTERISTIC,
                Characteristic {
                    state: state.clone(),
                    uuid: "ff02",
                    acquired,
                },
            )?
            .serve_at("/", fdo::ObjectManager)?
            .build()?;
        Ok(Self {
            bus,
            address: address.to_owned(),
            backend: LinuxBluezBackend::with_bus_address(address),
            state,
            _daemon: daemon,
        })
    }

    pub fn add_characteristic(&self, path: &str, uuid: &'static str) -> TestResult {
        self.bus.object_server().at(
            path,
            Characteristic {
                state: self.state.clone(),
                acquired: false,
                uuid,
            },
        )?;
        Ok(())
    }

    pub fn remove_adapter(&self) -> TestResult {
        self.bus.object_server().remove::<Adapter, _>(ADAPTER)?;
        Ok(())
    }

    pub fn property(&self, path: &str, iface: &str, key: &str, value: Value<'_>) -> TestResult {
        self.bus.emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(iface, HashMap::from([(key, value)]), Vec::<String>::new()),
        )?;
        Ok(())
    }
}
