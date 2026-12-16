use allblue_core::{Error, ErrorCode, Result};
use dbus::arg::{Append, AppendAll, Arg, IterAppend, ReadAll, Variant};
use dbus::blocking::{Proxy, SyncConnection};
use dbus::{message::MatchRule, Message, MessageType};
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
pub(super) use allblue_pal::bluez::snapshot::{Interfaces, Objects, Properties as Props, Snapshot};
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
        allblue_pal::bluez::request(&self.inner, path, iface, method, &args, self.timeout)
            .and_then(|reply| reply.read_all())
            .map_err(|e| method_error(iface, method, e))
    }
}
// BlueZ reports this reason only after the LE connection attempt was aborted.
// NoReply, InProgress, pairing errors and generic Failed do not establish that.
fn method_error(iface: &str, method: &str, e: dbus::Error) -> Error {
    let transient = iface == DEVICE
        && method == "Connect"
        && e.name() == Some("org.bluez.Error.Failed")
        && e.message() == Some("le-connection-abort-by-local");
    let e = error(e);
    if transient {
        e.with_transient_open()
    } else {
        e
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
    let (objects,): (Snapshot,) = bus.call("/", MANAGER, "GetManagedObjects", ())?;
    Ok(objects.0)
}

pub(super) fn join(worker: std::thread::JoinHandle<()>) {
    if worker.thread().id() != std::thread::current().id() {
        let _ = worker.join();
    }
}

pub(super) fn listen(
    backend: &super::adapter::LinuxBluezBackend,
    timeout: Duration,
) -> Result<(Connection, MatchRule<'static>)> {
    let bus = backend.bus(timeout)?;
    let daemon = bus
        .inner
        .with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", timeout);
    let (owner,): (String,) = daemon
        .method_call("org.freedesktop.DBus", "GetNameOwner", (BLUEZ,))
        .map_err(error)?;
    let rule = MatchRule::new()
        .with_type(MessageType::Signal)
        .with_strict_sender(owner);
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
        let worker = allblue_core::spawn_worker(
            Some("bluez-signals"),
            Box::new(move || {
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
            }),
        )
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

// Install matches before the initial snapshot. Well-known sender names follow
// BlueZ across restarts. Closing this private connection removes all matches.
pub(super) fn watch_adapters(bus: Connection) -> Result<Connection> {
    for rule in [
        "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Adapter1'",
        "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager'",
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
    ] {
        bus.inner.add_match_no_cb(rule).map_err(error)?;
    }
    Ok(bus)
}

impl Connection {
    pub(super) fn is_connected(&self) -> bool {
        self.inner.channel().is_connected()
    }

    pub(super) fn adapter_changed(&self) -> Result<bool> {
        // Bound cancellation latency without issuing any periodic D-Bus calls.
        let Some(message) = self
            .inner
            .channel()
            .blocking_pop_message(Duration::from_millis(100))
            .map_err(error)?
        else {
            return Ok(false);
        };
        Ok(
            match (message.interface().as_deref(), message.member().as_deref()) {
                (Some(PROPERTIES), Some("PropertiesChanged")) => {
                    let (_, props, invalid) =
                        message.read3::<String, Props, Vec<String>>().map_err(io)?;
                    props.contains_key("Powered") || invalid.iter().any(|name| name == "Powered")
                }
                (Some(MANAGER), Some("InterfacesAdded")) => message
                    .read2::<dbus::Path<'_>, Interfaces>()
                    .is_ok_and(|(_, interfaces)| interfaces.contains_key(ADAPTER)),
                (Some(MANAGER), Some("InterfacesRemoved")) => message
                    .read2::<dbus::Path<'_>, Vec<String>>()
                    .is_ok_and(|(_, interfaces)| interfaces.iter().any(|name| name == ADAPTER)),
                (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => true,
                _ => false,
            },
        )
    }
}

#[cfg(test)]
mod open_error_tests {
    use super::*;
    #[test]
    fn only_a_completed_local_connect_abort_allows_retry() {
        for (method, name, reason, retry) in [
            (
                "Connect",
                "org.bluez.Error.Failed",
                "le-connection-abort-by-local",
                true,
            ),
            ("Connect", "org.bluez.Error.Failed", "other", false),
            (
                "Connect",
                "org.bluez.Error.NotAuthorized",
                "le-connection-abort-by-local",
                false,
            ),
            (
                "Disconnect",
                "org.bluez.Error.Failed",
                "le-connection-abort-by-local",
                false,
            ),
        ] {
            let error = method_error(DEVICE, method, dbus::Error::new_custom(name, reason));
            assert_eq!(error.is_transient_open(), retry);
        }
    }
}
