use super::*;
use allblue_pal::bluez::{snapshot::Snapshot, Property};
use dbus::{
    channel::{BusType, Channel},
    Message, MessageType, Path,
};

const BLUEZ: &str = "org.bluez";
const DBUS: &str = "org.freedesktop.DBus";
const DEVICE: &str = "org.bluez.Device1";
const ADAPTER: &str = "org.bluez.Adapter1";
pub(super) const AGENT: &str = "/io/allblue/classic/agent";

fn host_error(e: dbus::Error) -> Error {
    let code = match e.name().unwrap_or("") {
        "org.bluez.Error.AuthenticationCanceled" | "org.bluez.Error.Canceled" => {
            ErrorCode::Cancelled
        }
        "org.bluez.Error.AuthenticationTimeout" | "org.freedesktop.DBus.Error.NoReply" => {
            ErrorCode::Timeout
        }
        "org.bluez.Error.AuthenticationRejected"
        | "org.bluez.Error.AuthenticationFailed"
        | "org.bluez.Error.NotAuthorized"
        | "org.freedesktop.DBus.Error.AccessDenied" => ErrorCode::Permission,
        "org.bluez.Error.DoesNotExist"
        | "org.freedesktop.DBus.Error.UnknownObject"
        | "org.freedesktop.DBus.Error.NameHasNoOwner"
        | "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.FileNotFound" => ErrorCode::NotFound,
        "org.bluez.Error.NotSupported" => ErrorCode::Unsupported,
        "org.bluez.Error.InProgress" | "org.bluez.Error.AlreadyExists" => ErrorCode::Busy,
        _ => ErrorCode::Io,
    };
    Error::new(code, e.to_string())
}

fn method(owner: &str, path: &str, interface: &str, member: &str) -> Result<Message> {
    Message::new_method_call(owner, path, interface, member)
        .map_err(|s| Error::new(ErrorCode::InvalidArg, s))
}

pub(super) fn prepare(
    operation: AccessOperation,
    endpoint: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    let bus = Channel::get_private(BusType::System).map_err(host_error)?;
    on_bus(&bus, operation, endpoint, interactive, remaining, handler)
}

pub(super) fn on_bus(
    bus: &Channel,
    operation: AccessOperation,
    endpoint: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    let call = |m| {
        bus.send_with_reply_and_block(m, remaining()?)
            .map_err(host_error)
    };
    // Pin the owner for the entire transaction, including incoming agent calls.
    let owner: String =
        call(method(DBUS, "/org/freedesktop/DBus", DBUS, "GetNameOwner")?.append1(BLUEZ))?
            .read1()
            .map_err(|_| Error::new(ErrorCode::Io, "Invalid BlueZ owner"))?;
    let Snapshot(objects) = call(method(
        &owner,
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
    )?)?
    .read1()
    .map_err(|_| Error::new(ErrorCode::Io, "Invalid BlueZ managed objects"))?;
    let mut adapters = objects
        .iter()
        .filter_map(|(path, i)| Some((path, i.get(ADAPTER)?)));
    let powered = |props: &allblue_pal::bluez::snapshot::Properties| {
        props.get("Powered").and_then(Property::flag) == Some(true)
    };
    let status = if adapters.clone().any(|(_, p)| powered(p)) {
        AccessStatus::Ready
    } else if adapters.next().is_some() {
        AccessStatus::PoweredOff
    } else {
        AccessStatus::Unavailable
    };
    if status != AccessStatus::Ready || operation == AccessOperation::Discover {
        return Ok(status);
    }
    if operation == AccessOperation::Select {
        return Ok(AccessStatus::Unsupported);
    }
    let ep =
        endpoint.ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Missing Classic endpoint"))?;
    let address = crate::config::parse_address(&ep.device_id)?;
    if operation == AccessOperation::Open && !ep.secure {
        return Ok(AccessStatus::Ready);
    }
    // A public address can occur on two adapters. Never pair an arbitrary match.
    let mut matches = objects.iter().filter_map(|(path, i)| {
        let p = i.get(DEVICE)?;
        let target = crate::config::parse_address(p.get("Address")?.text()?).ok()?;
        (target == address).then_some((path, p))
    });
    let Some((path, props)) = matches.next() else {
        return Ok(AccessStatus::Unavailable);
    };
    if matches.next().is_some() {
        return Err(Error::new(
            ErrorCode::Busy,
            "Peer appears on multiple BlueZ adapters",
        ));
    }
    if path
        .rsplit_once('/')
        .and_then(|(adapter, _)| objects.get(adapter)?.get(ADAPTER))
        .is_some_and(|p| !powered(p))
    {
        return Ok(AccessStatus::PoweredOff);
    }
    if props.get("Paired").and_then(Property::flag) == Some(true) {
        return Ok(AccessStatus::Ready);
    }
    if !interactive {
        return Ok(AccessStatus::PairingNeeded);
    }
    if handler.is_some() {
        let agent = Path::new(AGENT).map_err(|e| Error::new(ErrorCode::Internal, e))?;
        call(
            method(
                &owner,
                "/org/bluez",
                "org.bluez.AgentManager1",
                "RegisterAgent",
            )?
            .append2(agent, "KeyboardDisplay"),
        )?;
    }
    // Closing this private connection unregisters its agent on every return path.
    let serial = bus
        .send(method(&owner, path, DEVICE, "Pair")?)
        .map_err(|_| Error::disconnected())?;
    loop {
        let wait = remaining()?;
        if wait.is_zero() {
            return Err(Error::timeout());
        }
        let Some(mut message) = bus.blocking_pop_message(wait).map_err(host_error)? else {
            return Err(Error::timeout());
        };
        if message.get_reply_serial() == Some(serial) {
            if let Err(e) = message.as_result() {
                if e.name() != Some("org.bluez.Error.AlreadyExists") {
                    return Err(host_error(e));
                }
            }
            // Pair can race removal or an existing pair: verify the same object is bonded.
            let paired: dbus::arg::Variant<bool> = call(
                method(&owner, path, "org.freedesktop.DBus.Properties", "Get")?
                    .append2(DEVICE, "Paired"),
            )?
            .read1()
            .map_err(|_| Error::new(ErrorCode::Io, "Missing BlueZ Paired property"))?;
            return Ok(if paired.0 {
                AccessStatus::Ready
            } else {
                AccessStatus::PairingNeeded
            });
        }
        if message.msg_type() == MessageType::MethodCall
            && message.sender().as_deref() == Some(owner.as_str())
            && message.path().as_deref() == Some(AGENT)
            && message.interface().as_deref() == Some("org.bluez.Agent1")
        {
            if let Some(handler) = handler {
                let reply =
                    super::bluez_agent::reply(&message, path, &ep.device_id, handler, remaining)?;
                bus.send(reply).map_err(|_| Error::disconnected())?;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/bluez_pairing.rs"]
mod tests;
