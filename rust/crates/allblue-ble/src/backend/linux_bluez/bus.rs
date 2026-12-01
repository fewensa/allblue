use allblue_core::{Error, ErrorCode, Result};
use std::collections::BTreeMap;
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection, MessageIterator, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{message::Type, MatchRule};

pub(super) const BLUEZ: &str = "org.bluez";
pub(super) const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
pub(super) const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
pub(super) const ADAPTER: &str = "org.bluez.Adapter1";
pub(super) const DEVICE: &str = "org.bluez.Device1";
pub(super) const SERVICE: &str = "org.bluez.GattService1";
pub(super) const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
pub(super) type Props = BTreeMap<String, OwnedValue>;
pub(super) type Interfaces = BTreeMap<String, Props>;
pub(super) type Objects = BTreeMap<String, Interfaces>;
pub(super) type Options<'a> = BTreeMap<&'a str, Value<'a>>;

pub(super) fn io(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Io, error.to_string())
}

fn name(error: &zbus::Error) -> &str {
    match error {
        zbus::Error::MethodError(name, ..) => name.as_str(),
        _ => "",
    }
}

pub(super) fn unavailable(error: &zbus::Error) -> bool {
    matches!(
        name(error),
        "org.bluez.Error.NotSupported"
            | "org.bluez.Error.NotPermitted"
            | "org.freedesktop.DBus.Error.UnknownMethod"
    )
}

pub(super) fn error(error: zbus::Error) -> Error {
    let code = match name(&error) {
        "org.freedesktop.DBus.Error.AccessDenied"
        | "org.bluez.Error.NotAuthorized"
        | "org.bluez.Error.NotPermitted" => ErrorCode::Permission,
        "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner"
        | "org.bluez.Error.NotSupported" => ErrorCode::Unsupported,
        "org.freedesktop.DBus.Error.NoReply" | "org.freedesktop.DBus.Error.Timeout" => {
            ErrorCode::Timeout
        }
        "org.bluez.Error.NotConnected" => ErrorCode::Disconnected,
        _ if matches!(&error, zbus::Error::InputOutput(e) if e.kind() == std::io::ErrorKind::TimedOut) => {
            ErrorCode::Timeout
        }
        _ => ErrorCode::Io,
    };
    Error::new(code, error.to_string())
}

pub(super) fn open(address: Option<&str>, timeout: Duration) -> Result<Connection> {
    let builder = match address {
        Some(address) => Builder::address(address),
        None => Builder::system(),
    }
    .map_err(error)?;
    builder.method_timeout(timeout).build().map_err(|e| {
        // The socket error can be wrapped with the attempted address.
        let cause = std::error::Error::source(&e)
            .and_then(|source| source.downcast_ref::<std::sync::Arc<std::io::Error>>());
        let code = match cause.map(|e| e.kind()) {
            Some(std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => {
                ErrorCode::Unsupported
            }
            Some(std::io::ErrorKind::PermissionDenied) => ErrorCode::Permission,
            _ => return error(e),
        };
        Error::new(code, e.to_string())
    })
}

pub(super) fn proxy<'a>(
    bus: &'a Connection,
    path: &'a str,
    interface: &'static str,
) -> Result<Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(bus)
        .destination(BLUEZ)
        .map_err(error)?
        .path(path)
        .map_err(error)?
        .interface(interface)
        .map_err(error)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .map_err(error)
}

pub(super) fn objects(bus: &Connection) -> Result<Objects> {
    let wire: std::collections::HashMap<OwnedObjectPath, Interfaces> = proxy(bus, "/", MANAGER)?
        .call("GetManagedObjects", &())
        .map_err(error)?;
    Ok(wire
        .into_iter()
        .map(|(p, ifaces)| (p.to_string(), ifaces))
        .collect())
}

pub(super) fn join(worker: std::thread::JoinHandle<()>) {
    if worker.thread().id() != std::thread::current().id() {
        let _ = worker.join();
    }
}

pub(super) fn listen(
    backend: &super::adapter::LinuxBluezBackend,
    timeout: Duration,
    value_path: Option<&str>,
) -> Result<(Connection, MessageIterator)> {
    // A burst of signals must never fill a method caller's reply queue.
    let bus = backend.bus(timeout)?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&bus).map_err(error)?;
    let owner: zbus::names::OwnedUniqueName =
        dbus.inner().call("GetNameOwner", &BLUEZ).map_err(error)?;
    let mut rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(owner)
        .map_err(error)?;
    if let Some(path) = value_path {
        rule = rule
            .path(path)
            .map_err(error)?
            .interface(PROPERTIES)
            .map_err(error)?
            .member("PropertiesChanged")
            .map_err(error)?
            .arg(0, CHARACTERISTIC)
            .map_err(error)?;
    }
    let iterator = MessageIterator::for_match_rule(rule.build(), &bus, None).map_err(error)?;
    Ok((bus, iterator))
}

pub(super) struct Listener {
    bus: Connection,
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub fn spawn(
        bus: Connection,
        iterator: MessageIterator,
        mut accept: impl FnMut(Result<zbus::Message>) + Send + 'static,
    ) -> Result<Self> {
        use std::sync::atomic::Ordering;
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stopped.clone();
        let worker = std::thread::Builder::new()
            .name("bluez-signals".into())
            .spawn(move || {
                for message in iterator {
                    if stopping.load(Ordering::Acquire) {
                        return;
                    }
                    match message {
                        Ok(message) => accept(Ok(message)),
                        Err(e) => {
                            accept(Err(error(e)));
                            return;
                        }
                    }
                }
                if !stopping.load(Ordering::Acquire) {
                    accept(Err(Error::disconnected()));
                }
            })
            .map_err(io)?;
        Ok(Self {
            bus,
            stopped,
            worker: Some(worker),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = self.bus.clone().close();
        if let Some(worker) = self.worker.take() {
            join(worker);
        }
    }
}
