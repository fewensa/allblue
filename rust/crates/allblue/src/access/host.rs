use super::*;
use AccessStatus::*;

pub(super) fn discovery(t: Transport) -> Result<AccessStatus> {
    match t {
        Transport::All => {
            let mut observed = Unsupported;
            for t in [
                Transport::Ble,
                Transport::Classic,
                Transport::Usb,
                Transport::Serial,
            ] {
                match discovery(t) {
                    Ok(Ready) => return Ok(Ready),
                    Ok(Unsupported) => {}
                    Ok(status) => observed = status,
                    Err(error) => observed = AccessStatus::from_host_error(error, false)?,
                }
            }
            Ok(observed)
        }
        #[cfg(feature = "ble")]
        Transport::Ble => ble(),
        #[cfg(feature = "net")]
        Transport::Net => Ok(network(None)),
        _ => crate::native::snapshot(t).map(|_| Ready),
    }
}

#[cfg(feature = "ble")]
fn ble() -> Result<AccessStatus> {
    use crate::ble::BleAdapterState as State;
    Ok(match crate::ble::adapter_state()? {
        State::On => Ready,
        State::Off => PoweredOff,
        State::Unsupported => Unsupported,
        State::Unauthorized if cfg!(target_vendor = "apple") => Denied,
        State::Unauthorized => PermissionNeeded,
        State::Unknown if cfg!(target_vendor = "apple") => RequiresOperation,
        State::Unknown => Unknown,
    })
}

#[cfg(feature = "net")]
fn network(host: Option<&str>) -> AccessStatus {
    if cfg!(target_os = "ios")
        && !host.is_some_and(|s| {
            s.eq_ignore_ascii_case("localhost")
                || s.parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        })
    {
        RequiresOperation
    } else {
        Ready
    }
}

pub(super) fn endpoint(
    ep: &mut Endpoint,
    op: AccessOperation,
    interactive: bool,
    budget: Option<Duration>,
) -> Result<AccessStatus> {
    let _ = (op, interactive, budget);
    match ep {
        Endpoint::Custom(_) => Ok(if op == AccessOperation::Select {
            Unsupported
        } else {
            Ready
        }),
        #[cfg(feature = "net")]
        Endpoint::Tcp(e) => Ok(if op == AccessOperation::Select {
            Unsupported
        } else {
            network(Some(&e.host))
        }),
        #[cfg(feature = "net")]
        Endpoint::Udp(e) => Ok(if op == AccessOperation::Select {
            Unsupported
        } else {
            network(Some(&e.remote_host))
        }),
        #[cfg(feature = "ble")]
        Endpoint::Ble(e) => {
            let status = ble()?;
            Ok(if status == Ready && e.device_id.is_empty() {
                SelectionNeeded
            } else {
                status
            })
        }
        #[cfg(feature = "classic")]
        Endpoint::Classic(e) => {
            let devices = crate::native::snapshot(Transport::Classic)?;
            if e.device_id.is_empty() {
                return Ok(SelectionNeeded);
            }
            Ok(
                match devices
                    .iter()
                    .find(|d| d.id == e.device_id)
                    .map(|d| &d.detail)
                {
                    Some(crate::DeviceDetail::Classic(detail))
                        if detail.paired || !e.secure && op == AccessOperation::Open =>
                    {
                        Ready
                    }
                    Some(crate::DeviceDetail::Classic(_)) => PairingNeeded,
                    _ => Unavailable,
                },
            )
        }
        #[cfg(feature = "usb")]
        Endpoint::Usb(e) => usb(e, interactive, budget),
        #[cfg(feature = "serial")]
        Endpoint::Serial(e) => {
            if let Some(fd) = e.android_fd {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                return allblue_serial::duplicate_descriptor(fd).map(|_| Ready);
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                {
                    let _ = fd;
                    return Ok(Unsupported);
                }
            }
            if e.path.is_empty() {
                return Ok(SelectionNeeded);
            }
            #[cfg(unix)]
            return path_access(&e.path);
            #[cfg(not(unix))]
            Ok(
                if crate::native::snapshot(Transport::Serial)?
                    .iter()
                    .any(|d| d.id.eq_ignore_ascii_case(&e.path))
                {
                    Ready
                } else {
                    Unavailable
                },
            )
        }
    }
}

#[cfg(all(
    unix,
    any(feature = "serial", all(target_os = "linux", feature = "usb"))
))]
fn path_access(path: &str) -> Result<AccessStatus> {
    use nix::errno::Errno;
    use nix::unistd::{access, AccessFlags};
    Ok(match access(path, AccessFlags::R_OK | AccessFlags::W_OK) {
        Ok(()) => Ready,
        Err(Errno::EACCES | Errno::EPERM) => Denied,
        Err(Errno::ENOENT | Errno::ENOTDIR) => Unavailable,
        Err(error) => return Err(Error::new(ErrorCode::Io, error.to_string())),
    })
}

#[cfg(feature = "usb")]
fn usb(
    e: &mut crate::usb::UsbEndpoint,
    interactive: bool,
    budget: Option<Duration>,
) -> Result<AccessStatus> {
    let _ = (interactive, budget);
    if let Some(fd) = e.android_fd {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        return allblue_usb::backend::android_fd::duplicate_descriptor(fd).map(|_| Ready);
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = fd;
            return Ok(Unsupported);
        }
    }
    let devices = crate::native::snapshot(Transport::Usb)?;
    let mut matches = devices.iter().filter(|d| {
        let crate::DeviceDetail::Usb(u) = &d.detail else {
            return false;
        };
        u.vid == e.vid
            && u.pid == e.pid
            && e.device_id.as_deref().is_none_or(|id| id == d.id)
            && e.serial_number
                .as_ref()
                .is_none_or(|wanted| u.serial_number.as_ref() == Some(wanted))
    });
    let Some(found) = matches.next() else {
        return Ok(Unavailable);
    };
    if matches.next().is_some() {
        return Ok(SelectionNeeded);
    }
    e.device_id = Some(found.id.clone());
    #[cfg(target_os = "android")]
    return allblue_usb::backend::android_host::access(
        e,
        interactive,
        budget.map_or(e.open_timeout, |b| b.min(e.open_timeout)),
    )
    .map(|_| Ready);

    #[cfg(target_os = "linux")]
    if let Some((bus, address)) = found
        .id
        .strip_prefix("usb:")
        .and_then(|s| s.split_once(':'))
    {
        if let (Ok(bus), Ok(address)) = (bus.parse::<u8>(), address.parse::<u8>()) {
            return path_access(&format!("/dev/bus/usb/{bus:03}/{address:03}"));
        }
    }
    #[cfg(not(target_os = "android"))]
    Ok(Ready)
}
