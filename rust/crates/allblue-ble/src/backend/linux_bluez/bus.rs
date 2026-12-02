use allblue_core::{Error, ErrorCode, Result};
use dbus::arg::{Append, AppendAll, Arg, IterAppend, ReadAll, Variant};
use dbus::blocking::{Proxy, SyncConnection};
use dbus::{message::MatchRule, Message, MessageType};
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
pub(super) const BLUEZ: &str = "org.bluez";
pub(super) const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
pub(super) const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
pub(super) const ADAPTER: &str = "org.bluez.Adapter1";
pub(super) const DEVICE: &str = "org.bluez.Device1";
pub(super) const SERVICE: &str = "org.bluez.GattService1";
pub(super) const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
pub(super) use allblue_pal::bluez::{Interfaces, Props};

pub(super) type Objects = BTreeMap<String, Interfaces>;
/// BlueZ method options share the a{sv} signature even when no keys are set.
pub(super) enum Options<'a> {
    Empty,
    Discovery { duplicate: bool },
    Write(&'a str),
}

impl Append for Options<'_> {
    fn append_by_ref(&self, iter: &mut IterAppend<'_>) {
        iter.append_dict(
            &<&str>::signature(),
            &Variant::<bool>::signature(),
            |dict| match self {
                Self::Empty => {}
                Self::Discovery { duplicate } => {
                    dict.append_dict_entry(|e| {
                        e.append("Transport");
                        e.append(Variant("le"));
                    });
                    if *duplicate {
                        dict.append_dict_entry(|e| {
                            e.append("DuplicateData");
                            e.append(Variant(true));
                        });
                    }
                }
                Self::Write(mode) => dict.append_dict_entry(|e| {
                    e.append("type");
                    e.append(Variant(*mode));
                }),
            },
        );
    }
}
pub(super) struct Connection {
    inner: SyncConnection,
    timeout: Duration,
}

impl Connection {
    pub fn proxy<'a>(&'a self, path: &'a str) -> Proxy<'a, &'a SyncConnection> {
        self.inner.with_proxy(BLUEZ, path, self.timeout)
    }

    pub fn call<A: AppendAll, R: ReadAll>(
        &self,
        path: &str,
        iface: &str,
        method: &str,
        args: A,
    ) -> Result<R> {
        self.proxy(path)
            .method_call(iface, method, args)
            .map_err(error)
    }
}
pub(super) fn io(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Io, error.to_string())
}

pub(super) fn unavailable(error: &dbus::Error) -> bool {
    matches!(
        error.name().unwrap_or(""),
        "org.bluez.Error.NotSupported"
            | "org.bluez.Error.NotPermitted"
            | "org.freedesktop.DBus.Error.UnknownMethod"
    )
}

pub(super) fn error(error: dbus::Error) -> Error {
    let code = match error.name().unwrap_or("") {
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
        _ => ErrorCode::Io,
    };
    Error::new(code, error.to_string())
}

pub(super) fn open(address: Option<&str>, timeout: Duration) -> Result<Connection> {
    let inner = match address {
        Some(address) if address.contains('\0') => return Err(io("Invalid bus address")),
        Some(address) => SyncConnection::new_address(address),
        None => SyncConnection::new_system(),
    }
    .map_err(|e| match e.name() {
        Some("org.freedesktop.DBus.Error.FileNotFound" | "org.freedesktop.DBus.Error.NoServer") => {
            Error::new(ErrorCode::Unsupported, e.to_string())
        }
        _ => error(e),
    })?;
    Ok(Connection { inner, timeout })
}

pub(super) fn objects(bus: &Connection) -> Result<Objects> {
    let (wire,): (allblue_pal::bluez::ManagedObjects,) =
        bus.call("/", MANAGER, "GetManagedObjects", ())?;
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
) -> Result<(Connection, MatchRule<'static>)> {
    let bus = backend.bus(timeout)?;
    let daemon = bus
        .inner
        .with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", timeout);
    let (owner,): (String,) = daemon
        .method_call("org.freedesktop.DBus", "GetNameOwner", (BLUEZ,))
        .map_err(error)?;
    let mut rule = MatchRule::new()
        .with_type(MessageType::Signal)
        .with_strict_sender(owner);
    if let Some(path) = value_path {
        rule = rule
            .with_path(path.to_owned())
            .with_interface(PROPERTIES)
            .with_member("PropertiesChanged");
    }
    bus.inner
        .add_match_no_cb(&rule.match_str())
        .map_err(error)?;
    Ok((bus, rule))
}

pub(super) struct Listener {
    stopped: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub fn spawn(
        bus: Connection,
        rule: MatchRule<'static>,
        mut accept: impl FnMut(Result<Message>) + Send + 'static,
    ) -> Result<Self> {
        let stopped = Arc::new(AtomicBool::new(false));
        let stopping = stopped.clone();
        let worker = std::thread::Builder::new()
            .name("bluez-signals".into())
            .spawn(move || {
                while !stopping.load(Ordering::Acquire) {
                    match bus
                        .inner
                        .channel()
                        .blocking_pop_message(Duration::from_millis(50))
                    {
                        Ok(Some(message)) if rule.matches(&message) => accept(Ok(message)),
                        Ok(_) => {}
                        Err(e) => {
                            accept(Err(error(e)));
                            break;
                        }
                    }
                }
            })
            .map_err(io)?;
        Ok(Self {
            stopped,
            worker: Some(worker),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            join(worker);
        }
    }
}
