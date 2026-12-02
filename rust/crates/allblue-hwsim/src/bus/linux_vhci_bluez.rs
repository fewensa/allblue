//! Isolated system bus and a pair of virtual radios.
pub use super::bluez_gatt::{GattApplication, GattPeripheral};
pub use super::bluez_profile::SppProfile;
use std::{
    fs, io,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::{Builder, TempDir};
use zbus::{
    blocking::{connection, Connection, Proxy},
    zvariant::OwnedValue,
};
pub type BusResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const CENTRAL: &str = "/org/bluez/hci0";
pub const PERIPHERAL: &str = "/org/bluez/hci1";
const ADAPTER: &str = "org.bluez.Adapter1";
fn config(address: &str) -> String {
    format!(
        r#"<busconfig><listen>{address}</listen><type>system</type><auth>EXTERNAL</auth><policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/><allow user="*"/></policy></busconfig>"#
    )
}
fn executable(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    names.iter().find_map(|name| {
        std::env::split_paths(&path)
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    })
}
/// BlueZ owns the kernel management socket globally, even on a private D-Bus.
pub fn prerequisites() -> io::Result<()> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/vhci")?;
    for names in [
        &["dbus-daemon"][..],
        &[
            "btvirt",
            "/usr/libexec/bluetooth/btvirt",
            "/usr/lib/bluetooth/btvirt",
        ],
        &[
            "bluetoothd",
            "/usr/libexec/bluetooth/bluetoothd",
            "/usr/lib/bluetooth/bluetoothd",
        ],
    ] {
        if executable(names).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("missing {}", names[0]),
            ));
        }
    }
    if fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut d| d.next().is_some())
        || fs::read_dir("/proc")?.flatten().any(|e| {
            fs::read_to_string(e.path().join("comm")).is_ok_and(|s| s.trim() == "bluetoothd")
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "Bluetooth already in use",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RadioMode {
    LowEnergy,
    Dual,
}

pub struct BluezBus {
    address: String,
    dir: TempDir,
    children: Vec<Child>,
    bus: Option<Connection>,
    owns_radios: bool,
}
impl BluezBus {
    pub(super) fn private_bus() -> BusResult<Self> {
        let dir = Builder::new().prefix("allblue-vhil-").tempdir_in("/tmp")?;
        let address = format!("unix:path={}", dir.path().join("bus").display());
        let mut this = Self {
            address,
            dir,
            children: Vec::new(),
            bus: None,
            owns_radios: false,
        };
        let policy = this.dir.path().join("system.conf");
        fs::write(&policy, config(&this.address))?;
        let mut dbus = Command::new("dbus-daemon");
        dbus.arg("--nofork")
            .arg("--nopidfile")
            .arg(format!("--config-file={}", policy.display()));
        this.spawn(dbus)?;
        let deadline = Instant::now() + Duration::from_secs(8);
        let conn = loop {
            this.running()?;
            if this.dir.path().join("bus").exists() {
                if let Ok(c) = this.client_builder()?.build() {
                    break c;
                }
            }
            if Instant::now() >= deadline {
                return Err("private D-Bus startup timed out".into());
            }
            thread::sleep(Duration::from_millis(10));
        };
        this.bus = Some(conn);
        Ok(this)
    }

    pub fn start(mode: RadioMode) -> BusResult<Self> {
        prerequisites()?;
        let mut this = Self::private_bus()?;
        let conn = this.connection()?.clone();
        let deadline = Instant::now() + Duration::from_secs(8);

        let mut btvirt = Command::new(
            executable(&[
                "btvirt",
                "/usr/libexec/bluetooth/btvirt",
                "/usr/lib/bluetooth/btvirt",
            ])
            .ok_or("btvirt missing")?,
        );
        // Dual-mode controllers get distinct public addresses from btvirt.
        btvirt.arg("-l2");
        this.spawn(btvirt)?;
        this.owns_radios = true;
        let mut daemon = Command::new(
            executable(&[
                "bluetoothd",
                "/usr/libexec/bluetooth/bluetoothd",
                "/usr/lib/bluetooth/bluetoothd",
            ])
            .ok_or("bluetoothd missing")?,
        );
        let settings = this.dir.path().join("main.conf");
        let controller_mode = match mode {
            RadioMode::LowEnergy => "le",
            RadioMode::Dual => "dual",
        };
        fs::write(
            &settings,
            format!("[General]\nName=ALLBlue\nControllerMode={controller_mode}\n[Policy]\nAutoEnable=false\n"),
        )?;
        daemon
            .args(["--nodetach", "--experimental", "--configfile"])
            .arg(settings)
            .env("DBUS_SYSTEM_BUS_ADDRESS", &this.address)
            .env("STATE_DIRECTORY", this.dir.path());
        this.spawn(daemon)?;

        for path in [CENTRAL, PERIPHERAL] {
            let adapter = Proxy::new(&conn, "org.bluez", path, ADAPTER)?;
            loop {
                this.running()?;
                let props =
                    Proxy::new(&conn, "org.bluez", path, "org.freedesktop.DBus.Properties")?;
                match props.call::<_, _, OwnedValue>("Get", &(ADAPTER, "Address")) {
                    Ok(_) => break,
                    Err(error) if Instant::now() >= deadline => {
                        return Err(
                            format!("virtual adapter {path} did not appear: {error}").into()
                        );
                    }
                    Err(_) => (),
                }
                thread::sleep(Duration::from_millis(20));
            }
            adapter.set_property("Powered", true)?;
        }
        let peripheral = Proxy::new(&conn, "org.bluez", PERIPHERAL, ADAPTER)?;
        peripheral.set_property("Discoverable", true)?;
        Ok(this)
    }
    fn spawn(&mut self, mut cmd: Command) -> io::Result<()> {
        self.children
            .push(cmd.stdin(Stdio::null()).stdout(Stdio::null()).spawn()?);
        Ok(())
    }
    fn running(&mut self) -> io::Result<()> {
        for child in &mut self.children {
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!(
                    "virtual radio daemon exited: {status}"
                )));
            }
        }
        Ok(())
    }
    pub(super) fn client_builder(&self) -> zbus::Result<connection::Builder<'static>> {
        Ok(connection::Builder::address(self.address.as_str())?
            .method_timeout(Duration::from_secs(15)))
    }
    pub fn address(&self) -> &str {
        &self.address
    }
    pub fn connection(&self) -> BusResult<&Connection> {
        self.bus
            .as_ref()
            .ok_or_else(|| "private D-Bus unavailable".into())
    }
    pub fn peripheral_address(&self) -> BusResult<String> {
        Ok(
            Proxy::new(self.connection()?, "org.bluez", PERIPHERAL, ADAPTER)?
                .get_property("Address")?,
        )
    }
    pub fn discover_peripheral(
        &self,
        timeout: Duration,
        advertise: impl FnOnce() -> BusResult<()>,
    ) -> BusResult<String> {
        let c = self.connection()?;
        let adapter = Proxy::new(c, "org.bluez", CENTRAL, ADAPTER)?;
        let filter =
            std::collections::HashMap::from([("Transport", zbus::zvariant::Value::from("le"))]);
        adapter.call::<_, _, ()>("SetDiscoveryFilter", &(filter,))?;
        adapter.call::<_, _, ()>("StartDiscovery", &())?;
        // btvirt reports an advertisement on enable. Arm the central first.
        if let Err(error) = advertise() {
            let _ = adapter.call::<_, _, ()>("StopDiscovery", &());
            return Err(error);
        }
        let manager = Proxy::new(c, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager")?;
        let deadline = Instant::now() + timeout;
        let found = loop {
            let objects: zbus::fdo::ManagedObjects = manager.call("GetManagedObjects", &())?;
            if let Some(address) = objects.iter().find_map(|(path, objects)| {
                let props = objects.get("org.bluez.Device1")?;
                if !path.as_str().starts_with("/org/bluez/hci0/")
                    || !props.contains_key("ManufacturerData")
                {
                    return None;
                }
                props
                    .get("Address")
                    .and_then(|v| <&str>::try_from(v).ok())
                    .map(str::to_owned)
            }) {
                break Ok(address);
            }
            if Instant::now() >= deadline {
                break Err(format!(
                    "virtual advertisement absent on central; visible objects {:?}",
                    objects.keys().collect::<Vec<_>>()
                )
                .into());
            }
            thread::sleep(Duration::from_millis(20));
        };
        adapter.call::<_, _, ()>("StopDiscovery", &())?;
        found
    }
}
impl Drop for BluezBus {
    fn drop(&mut self) {
        if let Some(conn) = self.bus.take() {
            let _ = conn.close();
        }
        for child in self.children.iter_mut().rev() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if self.owns_radios {
            let deadline = Instant::now() + Duration::from_secs(5);
            while fs::read_dir("/sys/class/bluetooth")
                .is_ok_and(|mut entries| entries.next().is_some())
            {
                if Instant::now() >= deadline {
                    eprintln!("Virtual Bluetooth adapters still present after teardown");
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_config_and_distinct_adapter_paths() -> BusResult<()> {
        assert!(config("unix:path=/tmp/test-bus").contains("<auth>EXTERNAL</auth>"));
        assert_ne!(
            zbus::zvariant::ObjectPath::try_from(CENTRAL)?,
            zbus::zvariant::ObjectPath::try_from(PERIPHERAL)?
        );
        Ok(())
    }
}
