use super::*;
use AccessStatus::*;

pub(super) fn discovery(
    t: Transport,
    interactive: bool,
    control: &OpenControl,
    purpose: AccessPurpose,
) -> Result<AccessStatus> {
    crate::check_transport(t)?;
    #[cfg(target_env = "ohos")]
    if !matches!(t, Transport::All | Transport::Net) {
        return ohos_access(t, AccessOperation::Discover, "", interactive, control);
    }
    #[cfg(all(target_os = "android", any(feature = "ble", feature = "classic")))]
    if (t == Transport::Ble && cfg!(feature = "ble"))
        || (t == Transport::Classic && cfg!(feature = "classic"))
    {
        return super::android::bluetooth(AccessOperation::Discover, t, "", interactive, control);
    }
    match t {
        Transport::All => {
            let mut observed = Unsupported;
            let mut ready = false;
            for &t in crate::supported_transports() {
                match discovery(t, interactive, control, purpose) {
                    Ok(Ready) if !interactive => return Ok(Ready),
                    Ok(Ready) => ready = true,
                    Ok(state @ (Cancelled | Timeout)) => return Ok(state),
                    Ok(Unsupported) => {}
                    Ok(status) => observed = status,
                    Err(error) => observed = AccessStatus::from_host_error(error, false)?,
                }
            }
            Ok(if ready { Ready } else { observed })
        }
        #[cfg(feature = "ble")]
        Transport::Ble => ble(),
        #[cfg(feature = "classic")]
        Transport::Classic => allblue_classic::access::prepare(
            AccessOperation::Discover,
            None,
            interactive,
            &|| Ok(control.remaining()?.unwrap_or(Duration::from_secs(30))),
            None,
        )
        .map(|(state, _)| state),
        #[cfg(feature = "net")]
        Transport::Net => Ok(network(|| true, purpose)),
        _ => crate::native::snapshot(t).map(|_| Ready),
    }
}

#[cfg(feature = "ble")]
fn ble() -> Result<AccessStatus> {
    use crate::ble::BleAdapterState as State;
    #[cfg(target_vendor = "apple")]
    if let Some(state) = apple::bluetooth_prerequisite() {
        return Ok(state);
    }
    Ok(match crate::ble::adapter_state()? {
        State::On => Ready,
        State::Off => PoweredOff,
        State::Unsupported => Unsupported,
        State::Unauthorized if cfg!(target_vendor = "apple") => Denied,
        State::Unauthorized => PermissionNeeded,
        State::Unknown => Unknown,
    })
}

pub(super) fn local_network(interactive: bool, control: &OpenControl) -> Result<AccessStatus> {
    #[cfg(all(feature = "net", any(target_os = "ios", target_os = "macos")))]
    return apple::local_network::access(interactive, control);
    #[cfg(all(feature = "net", target_env = "ohos"))]
    return ohos_access(
        Transport::Net,
        AccessOperation::LocalNetwork,
        "",
        interactive,
        control,
    );
    #[cfg(all(feature = "net", target_os = "android"))]
    return super::android::local_network(interactive, control);
    #[cfg(not(all(
        feature = "net",
        any(
            target_os = "ios",
            target_os = "macos",
            target_os = "android",
            target_env = "ohos"
        )
    )))]
    {
        let _ = (interactive, control);
        Ok(Unsupported)
    }
}

#[cfg(feature = "net")]
fn network(uses_lan: impl FnOnce() -> bool, purpose: AccessPurpose) -> AccessStatus {
    #[cfg(target_os = "ios")]
    return ios_network(uses_lan(), purpose, || {
        apple::has_usage("NSLocalNetworkUsageDescription")
    });
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (uses_lan, purpose);
        Ready
    }
}

#[cfg(feature = "net")]
fn udp_uses_lan(endpoint: &crate::net::UdpEndpoint) -> bool {
    local_target(&endpoint.remote_host)
        || endpoint
            .multicast_group
            .as_deref()
            .is_some_and(local_target)
}

#[cfg(all(feature = "net", any(test, target_os = "ios")))]
fn ios_network(
    uses_lan: bool,
    purpose: AccessPurpose,
    configured: impl FnOnce() -> bool,
) -> AccessStatus {
    if !uses_lan {
        return Ready;
    }
    match (configured(), purpose) {
        (false, _) => MissingConfiguration,
        (true, AccessPurpose::Query) => RequiresOperation,
        (true, AccessPurpose::Operation) => Ready,
    }
}

#[cfg(feature = "net")]
fn local_target(host: &str) -> bool {
    use std::net::IpAddr;
    let host = host.trim_end_matches('.');
    if host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    match literal
        .split('%')
        .next()
        .unwrap_or(literal)
        .parse::<IpAddr>()
    {
        Ok(IpAddr::V4(ip)) => {
            ip.is_private() || ip.is_link_local() || ip.is_multicast() || ip.is_broadcast()
        }
        Ok(IpAddr::V6(ip)) => {
            let prefix = ip.segments()[0];
            // Link-local (fe80::/10) and unique local (fc00::/7).
            (prefix & 0xffc0) == 0xfe80 || (prefix & 0xfe00) == 0xfc00 || ip.is_multicast()
        }
        Err(_) => !host.contains('.') || host.to_ascii_lowercase().ends_with(".local"),
    }
}

pub(super) fn endpoint(
    ep: &mut Endpoint,
    op: AccessOperation,
    interactive: bool,
    control: &OpenControl,
    purpose: AccessPurpose,
) -> Result<AccessStatus> {
    let budget = control.remaining()?;
    ep.check_transport()?;
    let _ = (op, interactive, budget, purpose);
    #[cfg(target_env = "ohos")]
    match ep {
        #[cfg(feature = "ble")]
        Endpoint::Ble(e) => {
            if e.device_id.is_empty() {
                return Ok(SelectionNeeded);
            }
            return ohos_access(Transport::Ble, op, &e.device_id, interactive, control);
        }
        #[cfg(feature = "serial")]
        Endpoint::Serial(e) => {
            return allblue_serial::backend::ohos::access(e, op, interactive, control)
        }
        _ => {}
    }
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
            network_target(
                network(|| local_target(&e.host), purpose),
                e.wifi.as_ref(),
                e.bind.is_some(),
                budget,
                crate::net::hotspot::association_ready,
            )?
        }),
        #[cfg(feature = "net")]
        Endpoint::Udp(e) => Ok(if op == AccessOperation::Select {
            Unsupported
        } else {
            network_target(
                network(|| udp_uses_lan(e), purpose),
                e.wifi.as_ref(),
                e.bind.is_some(),
                budget,
                crate::net::hotspot::association_ready,
            )?
        }),
        #[cfg(feature = "ble")]
        Endpoint::Ble(e) => {
            #[cfg(target_os = "android")]
            let status =
                super::android::bluetooth(op, Transport::Ble, &e.device_id, interactive, control)?;
            #[cfg(not(target_os = "android"))]
            let status = ble()?;
            Ok(if status == Ready && e.device_id.is_empty() {
                SelectionNeeded
            } else {
                status
            })
        }
        #[cfg(feature = "classic")]
        Endpoint::Classic(e) => classic(e, op, interactive, control, None),
        #[cfg(all(feature = "usb", target_os = "ios"))]
        Endpoint::Usb(_) => Ok(Unsupported),
        #[cfg(all(feature = "usb", not(target_os = "ios")))]
        Endpoint::Usb(e) => usb(e, interactive, control),
        #[cfg(all(feature = "serial", target_os = "ios"))]
        Endpoint::Serial(_) => Ok(Unsupported),
        #[cfg(all(feature = "serial", not(target_os = "ios")))]
        Endpoint::Serial(e) => {
            #[cfg(target_os = "android")]
            if allblue_serial::backend::android_usb_serial::is_host_endpoint(e) {
                return allblue_serial::backend::android_usb_serial::access_with_control(
                    e,
                    interactive,
                    budget.unwrap_or(Duration::from_secs(30)),
                    control,
                )
                .map(|_| Ready);
            }
            if let Some(fd) = e.android_fd {
                #[cfg(any(
                    all(target_os = "linux", not(target_env = "ohos")),
                    target_os = "android"
                ))]
                return allblue_serial::duplicate_descriptor(fd).map(|_| Ready);
                #[cfg(not(any(
                    all(target_os = "linux", not(target_env = "ohos")),
                    target_os = "android"
                )))]
                {
                    let _ = fd;
                    return Ok(Unsupported);
                }
            }
            if e.path.is_empty() {
                return Ok(SelectionNeeded);
            }
            #[cfg(any(
                all(target_os = "linux", not(target_env = "ohos")),
                target_os = "macos",
                target_os = "android"
            ))]
            return path_access(&e.path);
            #[cfg(not(any(
                all(target_os = "linux", not(target_env = "ohos")),
                target_os = "macos",
                target_os = "android"
            )))]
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
    any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android"
    ),
    any(
        feature = "serial",
        all(target_os = "linux", not(target_env = "ohos"), feature = "usb")
    )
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

#[cfg(all(feature = "usb", not(target_os = "ios")))]
fn usb(
    e: &mut crate::usb::UsbEndpoint,
    interactive: bool,
    control: &OpenControl,
) -> Result<AccessStatus> {
    let _ = (interactive, control);
    if let Some(fd) = e.android_fd {
        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "android"
        ))]
        return allblue_usb::backend::android_fd::duplicate_descriptor(fd).map(|_| Ready);
        #[cfg(not(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "android"
        )))]
        {
            let _ = fd;
            return Ok(Unsupported);
        }
    }
    crate::check_transport(Transport::Usb)?;
    let devices = crate::native::usb()?.devices()?;
    let mut matches = devices.iter().filter(|d| {
        let crate::DeviceDetail::Usb(u) = &d.detail else {
            return false;
        };
        u.vid == e.vid
            && u.pid == e.pid
            && e.device_id.as_deref().is_none_or(|id| id == d.id)
            && e.serial_number.as_deref().is_none_or(|wanted| {
                let raw = u.serial_number.as_deref();
                Some(wanted) == raw
                    || (e.device_id.is_some()
                        && Some(wanted) == raw.and_then(allblue_core::device_text))
            })
    });
    let Some(found) = matches.next() else {
        return Ok(Unavailable);
    };
    if matches.next().is_some() {
        return Ok(SelectionNeeded);
    }
    e.device_id = Some(found.id.clone());
    #[cfg(target_os = "android")]
    return allblue_usb::backend::android_host::access_with_control(
        e,
        interactive,
        control
            .remaining()?
            .map_or(e.open_timeout, |b| b.min(e.open_timeout)),
        control,
    )
    .map(|_| Ready);

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    if let Some((bus, address)) = found
        .id
        .strip_prefix("usb:")
        .and_then(|s| s.split_once(':'))
    {
        if let (Ok(bus), Ok(address)) = (bus.parse::<u8>(), address.parse::<u8>()) {
            return path_access(&format!("/dev/bus/usb/{bus:03}/{address:03}"));
        }
    }
    #[cfg(target_env = "ohos")]
    return allblue_usb::backend::ohos::right(
        &found.id,
        interactive,
        control
            .remaining()?
            .map_or(e.open_timeout, |b| b.min(e.open_timeout)),
    )
    .map(|_| Ready)
    .map_err(Into::into);
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    Ok(Ready)
}

#[cfg(feature = "net")]
fn network_target(
    lan: AccessStatus,
    wifi: Option<&crate::net::WifiHotspotConfig>,
    bound: bool,
    budget: Option<Duration>,
    association_ready: impl FnOnce(&crate::net::WifiHotspotConfig) -> Result<bool>,
) -> Result<AccessStatus> {
    if let Some(wifi) = wifi {
        if bound {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Specify wifi or an explicit network binding",
            ));
        }
        if lan == MissingConfiguration {
            return Ok(lan);
        }
        let mut cfg = wifi.clone();
        if let Some(budget) = budget {
            cfg.timeout = cfg.timeout.min(budget);
        }
        if !association_ready(&cfg)? {
            return Ok(RequiresOperation);
        }
    }
    Ok(lan)
}

#[cfg(feature = "classic")]
pub(super) fn classic(
    ep: &mut crate::classic::ClassicEndpoint,
    op: AccessOperation,
    interactive: bool,
    control: &OpenControl,
    handler: Option<&dyn crate::classic::PairingHandler>,
) -> Result<AccessStatus> {
    #[cfg(target_os = "android")]
    {
        let state =
            super::android::bluetooth(op, Transport::Classic, &ep.device_id, interactive, control)?;
        if state != Ready {
            return Ok(state);
        }
    }
    let start = std::time::Instant::now();
    let remaining = || {
        let local = ep
            .connect_timeout
            .checked_sub(start.elapsed())
            .ok_or_else(Error::timeout)?;
        Ok(control.remaining()?.map_or(local, |t| t.min(local)))
    };
    let (state, resolved) =
        allblue_classic::access::prepare(op, Some(ep), interactive, &remaining, handler)?;
    if let Some(resolved) = resolved {
        *ep = resolved;
    }
    Ok(state)
}

#[cfg(all(test, feature = "net"))]
mod tests {
    use super::*;
    #[test]
    fn ios_discovery_and_socket_access() -> Result<()> {
        assert_eq!(
            ios_network(true, AccessPurpose::Query, || true),
            RequiresOperation
        );
        assert_eq!(
            ios_network(true, AccessPurpose::Query, || false),
            MissingConfiguration
        );
        for configured in [false, true] {
            let discovery = ios_network(true, AccessPurpose::Operation, || configured);
            let open = network_target(discovery, None, false, None, |_| panic!("no hotspot"))?;
            for status in [discovery, open] {
                if configured {
                    status.require(false)?;
                } else {
                    let Err(error) = status.require(false) else {
                        panic!("missing usage description allowed LAN access");
                    };
                    assert_eq!(error.code(), ErrorCode::Permission);
                    assert_eq!(error.message(), "Missing application configuration");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn loopback_udp_open_checks_the_multicast_join_before_opening() -> Result<()> {
        let mut endpoint = crate::net::UdpEndpoint::new("127.0.0.1", 9100);
        let operation = AccessPurpose::Operation;
        assert_eq!(
            ios_network(udp_uses_lan(&endpoint), operation, || false),
            Ready
        );
        for group in ["239.255.0.1", "ff02::1"] {
            endpoint.multicast_group = Some(group.into());
            ios_network(udp_uses_lan(&endpoint), operation, || true).require(false)?;
            let status = ios_network(udp_uses_lan(&endpoint), operation, || false);
            let Err(error) = status.require(false) else {
                panic!("multicast join allowed without a usage description");
            };
            assert_eq!(error.code(), ErrorCode::Permission);
            assert_eq!(error.message(), "Missing application configuration");
        }
        Ok(())
    }

    #[test]
    fn ios_socket_open_only_requires_interaction_for_a_pending_join() -> Result<()> {
        use crate::net::{SsidMatch, WifiHotspotConfig};
        let wifi = WifiHotspotConfig::new(SsidMatch::Exact("printer".into()));
        let lan = ios_network(true, AccessPurpose::Operation, || true);
        for associated in [false, true] {
            let status = network_target(lan, Some(&wifi), false, None, |_| Ok(associated))?;
            assert_eq!(status.require(false).is_ok(), associated);
            status.require(true)?;
        }
        Ok(())
    }

    #[test]
    fn local_network_scope() {
        for target in [
            "printer",
            "printer.lOcAl.",
            "192.168.3.8",
            "169.254.2.3",
            "224.0.0.251",
            "[fe80::30%en0]",
            "febf::1",
            "fc00::7",
            "fd00::7",
            "ff02::1",
        ] {
            assert!(local_target(target), "{target}");
        }
        for target in [
            "127.0.0.1",
            "::1",
            "fec0::1",
            "localhost.",
            "8.8.8.8",
            "2606:4700:4700::1111",
            "example.com",
        ] {
            assert!(!local_target(target), "{target}");
        }
    }
}

#[cfg(all(target_vendor = "apple", any(feature = "net", feature = "ble")))]
#[path = "apple.rs"]
mod apple;

#[cfg(target_env = "ohos")]
fn ohos_access(
    transport: Transport,
    op: AccessOperation,
    id: &str,
    interactive: bool,
    control: &OpenControl,
) -> Result<AccessStatus> {
    let status = allblue_core::ohos::access(
        transport as u32,
        op,
        id,
        interactive,
        control.remaining()?.unwrap_or(Duration::from_secs(30)),
    )?;
    control.remaining()?;
    Ok(status)
}
