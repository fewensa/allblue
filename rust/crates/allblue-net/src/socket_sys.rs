use crate::{NetworkBinding, TcpEndpoint, UdpEndpoint};
use allblue_core::{Error, ErrorCode};
use socket2::{Domain, Socket, Type};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

pub(crate) fn error(e: io::Error) -> Error {
    let code = match e.kind() {
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => ErrorCode::InvalidArg,
        io::ErrorKind::PermissionDenied => ErrorCode::Permission,
        io::ErrorKind::TimedOut => ErrorCode::Timeout,
        io::ErrorKind::Unsupported => ErrorCode::Unsupported,
        _ => ErrorCode::Io,
    };
    let raw = e.raw_os_error();
    let err = Error::new(code, e.to_string());
    if let Some(os) = raw {
        err.with_os_error(os)
    } else {
        err
    }
}
pub(crate) fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

#[cfg(unix)]
pub(crate) fn index(name: &str) -> io::Result<u32> {
    let name = std::ffi::CString::new(name)?;
    // SAFETY: name is a live terminated interface name.
    let n = unsafe { libc::if_nametoindex(name.as_ptr()) };
    if n == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n)
    }
}

#[cfg(target_os = "android")]
pub(crate) fn require_android_lan(
    peer: Option<IpAddr>,
    bind: Option<&NetworkBinding>,
) -> io::Result<()> {
    use crate::discovery::interfaces;
    use allblue_pal::android_access;

    if !android_access::is_local_network_registered() {
        return Ok(());
    }
    let peer = peer.map(|ip| ip.to_canonical());
    let network = bind.and_then(|binding| binding.android_network_handle);
    let mut address = peer.map_or_else(String::new, |ip| ip.to_string());
    if let Some((peer, bind)) = peer.zip(bind).filter(|(peer, bind)| {
        network.is_none()
            && !peer.is_loopback()
            && !peer.is_unspecified()
            && !intrinsically_lan(*peer)
            && (bind.interface_index.is_some()
                || bind.interface_name.is_some()
                || bind.local_ip.is_some())
    }) {
        // An interface-only binding can route differently from the active network.
        // Query the grant only for a destination covered by that interface's prefix.
        let on_link = interfaces::active().is_ok_and(|links| bound_lan_peer(peer, bind, &links));
        if !on_link {
            return Ok(());
        }
        address.clear();
    }
    let allowed = android_access::permits_lan(&address, network).map_err(io::Error::other)?;
    if allowed {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Android Local Network permission required",
        ))
    }
}

#[cfg(target_os = "android")]
fn intrinsically_lan(peer: IpAddr) -> bool {
    match peer {
        IpAddr::V4(ip) => ip.is_link_local() || ip.is_multicast() || ip.is_broadcast(),
        IpAddr::V6(ip) => ip.is_unicast_link_local() || ip.is_multicast(),
    }
}

#[cfg(any(target_os = "android", test))]
fn bound_lan_peer(
    peer: IpAddr,
    bind: &NetworkBinding,
    links: &[crate::discovery::interfaces::Interface],
) -> bool {
    use crate::discovery::interfaces::InterfaceKind;
    let peer = peer.to_canonical();
    links.iter().any(|link| {
        if !link.matches(bind)
            || matches!(
                link.kind,
                InterfaceKind::Loopback | InterfaceKind::Cellular | InterfaceKind::Tunnel
            )
            || link.prefix_len == 0
        {
            return false;
        }
        let Some(local) = link.binding.local_ip else {
            return false;
        };
        let prefix = u32::from(link.prefix_len);
        match (peer, local) {
            (IpAddr::V4(peer), IpAddr::V4(local)) if prefix <= 32 => {
                (u32::from(peer) ^ u32::from(local)) >> (32 - prefix) == 0
            }
            (IpAddr::V6(peer), IpAddr::V6(local)) if prefix <= 128 => {
                (u128::from(peer) ^ u128::from(local)) >> (128 - prefix) == 0
            }
            _ => false,
        }
    })
}

pub(crate) fn socket(
    addr: SocketAddr,
    kind: Type,
    bind: Option<&NetworkBinding>,
    port: Option<u16>,
) -> io::Result<Socket> {
    bound_socket(addr, kind, bind, port, false)
}

pub(crate) fn bound_socket(
    addr: SocketAddr,
    kind: Type,
    bind: Option<&NetworkBinding>,
    port: Option<u16>,
    reuse: bool,
) -> io::Result<Socket> {
    #[cfg(target_os = "android")]
    require_android_lan(Some(addr.ip()), bind)?;
    let s = Socket::new(Domain::for_address(addr), kind, None)?;
    if reuse {
        s.set_reuse_address(true)?;
        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_vendor = "apple",
            target_os = "freebsd"
        ))]
        s.set_reuse_port(true)?;
    }
    let mut local = bind.and_then(|b| b.local_ip);
    if let Some(b) = bind {
        #[cfg(not(any(target_os = "android", target_env = "ohos")))]
        if b.android_network_handle.is_some() {
            return Err(invalid("Android network handle on another platform"));
        }
        #[cfg(target_os = "android")]
        if let Some(handle) = b.android_network_handle {
            use std::os::fd::AsRawFd;
            crate::hotspot::android::bind_socket(handle, s.as_raw_fd())?;
        }
        #[cfg(target_env = "ohos")]
        if let Some(handle) = b.android_network_handle {
            use std::os::fd::AsRawFd;
            crate::hotspot::ohos::bind_socket(handle, s.as_raw_fd())?;
        }
        #[cfg(unix)]
        {
            let idx = match (&b.interface_name, b.interface_index) {
                (Some(name), n) => {
                    let i = index(name)?;
                    if n.is_some_and(|v| v != i) {
                        return Err(invalid("Inconsistent interface name and index"));
                    }
                    Some(i)
                }
                (_, i) => i,
            };
            if let Some(i) = idx {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                {
                    let mut name = [0; libc::IF_NAMESIZE];
                    // SAFETY: name has IF_NAMESIZE bytes and is terminated on success.
                    if unsafe { libc::if_indextoname(i, name.as_mut_ptr()) }.is_null() {
                        return Err(io::Error::last_os_error());
                    }
                    // SAFETY: if_indextoname succeeded above.
                    let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
                    #[cfg(any(target_os = "android", target_env = "ohos"))]
                    let use_device = b.android_network_handle.is_none() && local.is_none();
                    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
                    let use_device = true;
                    if use_device {
                        s.bind_device(Some(name.to_bytes()))?
                    }
                }
                #[cfg(target_vendor = "apple")]
                {
                    let i = std::num::NonZeroU32::new(i).ok_or(invalid("Zero interface index"))?;
                    if addr.is_ipv4() {
                        s.bind_device_by_index_v4(Some(i))?
                    } else {
                        s.bind_device_by_index_v6(Some(i))?
                    }
                }
            }
        }
        #[cfg(windows)]
        if b.interface_index.is_some() || b.interface_name.is_some() {
            let interface = crate::discovery::interfaces::selected(b, addr.is_ipv4())?;
            let index = interface
                .binding
                .interface_index
                .ok_or(invalid("Missing interface index"))?;
            select_windows_interface(&s, index, addr.is_ipv4())?;
            local = interface.binding.local_ip;
        }
    }
    if local.is_some() || port.is_some() {
        let any = if addr.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        };
        let ip = local.take().unwrap_or(any);
        if ip.is_ipv4() != addr.is_ipv4() {
            return Err(invalid("Local and remote address families differ"));
        }
        s.bind(&SocketAddr::new(ip, port.unwrap_or(0)).into())?;
    }
    s.set_nonblocking(true)?;
    Ok(s)
}
#[cfg(windows)]
fn select_windows_interface(socket: &Socket, index: u32, v4: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        setsockopt, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, IP_UNICAST_IF, SOCKET_ERROR,
    };
    // Winsock takes the IPv4 interface index in network byte order and the IPv6 index in host byte order.
    let (level, option, value) = if v4 {
        (IPPROTO_IP, IP_UNICAST_IF, index.to_be())
    } else {
        (IPPROTO_IPV6, IPV6_UNICAST_IF, index)
    };
    // SAFETY: socket owns a live SOCKET and the DWORD remains readable for the call.
    if unsafe {
        setsockopt(
            socket.as_raw_socket() as _,
            level,
            option,
            std::ptr::from_ref(&value).cast(),
            size_of::<u32>() as _,
        )
    } == SOCKET_ERROR
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn resolve_addresses(
    host: &str,
    port: u16,
) -> io::Result<impl Iterator<Item = SocketAddr>> {
    let resolve = || (host, port).to_socket_addrs();
    #[cfg(target_os = "android")]
    return resolve_with_lan_check(host, || require_android_lan(None, None), resolve);
    #[cfg(not(target_os = "android"))]
    resolve()
}

#[cfg(any(target_os = "android", test))]
fn resolve_with_lan_check<T>(
    host: &str,
    check_lan: impl FnOnce() -> io::Result<()>,
    resolve: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host
        .rsplit_once('.')
        .is_some_and(|(label, suffix)| !label.is_empty() && suffix.eq_ignore_ascii_case("local"))
    {
        check_lan()?;
    }
    resolve()
}

pub(crate) fn tcp(ep: &TcpEndpoint) -> io::Result<Socket> {
    let start = Instant::now();
    let mut last = invalid("No matching TCP address");
    for addr in resolve_addresses(&ep.host, ep.port)? {
        let attempt = || {
            let s = socket(addr, Type::STREAM, ep.bind.as_ref(), None)?;
            s.set_tcp_nodelay(ep.nodelay)?;
            if let Some(ka) = &ep.keepalive {
                s.set_tcp_keepalive(
                    &socket2::TcpKeepalive::new()
                        .with_time(ka.idle)
                        .with_interval(ka.interval)
                        .with_retries(ka.retries),
                )?;
            }
            if let Some(n) = ep.recv_buffer_size {
                s.set_recv_buffer_size(n)?
            }
            if let Some(n) = ep.send_buffer_size {
                s.set_send_buffer_size(n)?
            }
            let left = ep
                .connect_timeout
                .checked_sub(start.elapsed())
                .ok_or(io::ErrorKind::TimedOut)?;
            s.connect_timeout(&addr.into(), left)?;
            s.set_nonblocking(true)?;
            Ok(s)
        };
        match attempt() {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub(crate) fn group(s: &Socket, ip: IpAddr, bind: Option<&NetworkBinding>) -> io::Result<()> {
    #[cfg(target_os = "android")]
    require_android_lan(Some(ip), bind)?;
    match ip {
        IpAddr::V4(group) => {
            let local = match bind.and_then(|b| b.local_ip) {
                Some(IpAddr::V4(ip)) => ip,
                _ => Ipv4Addr::UNSPECIFIED,
            };
            s.set_multicast_if_v4(&local)?;
            s.join_multicast_v4(&group, &local)
        }
        IpAddr::V6(group) => {
            let i = bind.and_then(|b| b.interface_index).unwrap_or(0);
            s.set_multicast_if_v6(i)?;
            s.join_multicast_v6(&group, i)
        }
    }
}
pub(crate) fn udp(ep: &UdpEndpoint) -> io::Result<(Socket, Option<SocketAddr>)> {
    if !(1..=65507).contains(&ep.max_datagram_size) {
        return Err(invalid("Invalid UDP datagram size"));
    }
    if ep.remote_host.is_empty() {
        let local = ep
            .bind
            .as_ref()
            .and_then(|b| b.local_ip)
            .unwrap_or(Ipv4Addr::UNSPECIFIED.into());
        let addr = SocketAddr::new(local, ep.local_port.unwrap_or(0));
        let s = socket(addr, Type::DGRAM, ep.bind.as_ref(), Some(addr.port()))?;
        if let Some(group_ip) = &ep.multicast_group {
            group(
                &s,
                group_ip
                    .parse()
                    .map_err(|_| invalid("Invalid multicast group"))?,
                ep.bind.as_ref(),
            )?;
        }
        return Ok((s, None));
    }
    let mut last = invalid("No matching UDP address");
    for addr in resolve_addresses(&ep.remote_host, ep.remote_port)? {
        let attempt = || {
            let s = socket(
                addr,
                Type::DGRAM,
                ep.bind.as_ref(),
                Some(ep.local_port.unwrap_or(0)),
            )?;
            s.set_broadcast(ep.broadcast)?;
            if let Some(name) = &ep.multicast_group {
                group(
                    &s,
                    name.parse()
                        .map_err(|_| invalid("Invalid multicast group"))?,
                    ep.bind.as_ref(),
                )?;
            }
            if ep.broadcast || ep.multicast_group.is_some() {
                Ok((s, Some(addr)))
            } else {
                s.connect(&addr.into())?;
                Ok((s, None))
            }
        };
        match attempt() {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub(crate) struct Events {
    pub read: bool,
    pub write: bool,
    pub failed: bool,
}
pub(crate) fn poll(s: &Socket, read: bool, write: bool, timeout: Duration) -> io::Result<Events> {
    #[cfg(unix)]
    use libc::{pollfd as PollFd, POLLERR, POLLHUP, POLLIN, POLLNVAL, POLLOUT};
    #[cfg(windows)]
    use windows_sys::Win32::Networking::WinSock::{
        POLLERR, POLLHUP, POLLNVAL, POLLRDNORM as POLLIN, POLLWRNORM as POLLOUT,
        WSAPOLLFD as PollFd,
    };
    #[cfg(unix)]
    let fd = std::os::fd::AsRawFd::as_raw_fd(s);
    #[cfg(windows)]
    let fd = std::os::windows::io::AsRawSocket::as_raw_socket(s) as usize;
    let mut p = PollFd {
        fd,
        events: if read { POLLIN } else { 0 } | if write { POLLOUT } else { 0 },
        revents: 0,
    };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    #[cfg(unix)]
    // SAFETY: one initialized pollfd refers to the borrowed socket for the call.
    let n = unsafe { libc::poll(&mut p, 1, ms) };
    #[cfg(windows)]
    // SAFETY: Winsock was initialized by Socket::new and p names a live socket.
    let n = unsafe { windows_sys::Win32::Networking::WinSock::WSAPoll(&mut p, 1, ms) };
    if n < 0 {
        #[cfg(unix)]
        return Err(io::Error::last_os_error());
        #[cfg(windows)]
        // SAFETY: querying the calling thread's last Winsock error takes no pointers.
        return Err(io::Error::from_raw_os_error(unsafe {
            windows_sys::Win32::Networking::WinSock::WSAGetLastError()
        }));
    }
    Ok(Events {
        read: p.revents & POLLIN != 0,
        write: p.revents & POLLOUT != 0,
        failed: p.revents & (POLLERR | POLLHUP | POLLNVAL) != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::interfaces::{Interface, InterfaceKind};

    #[test]
    fn denied_local_names_do_not_reach_the_resolver() -> io::Result<()> {
        for host in ["printer.local", "Printer.LoCaL.", "a.b.local"] {
            let denied: io::Result<()> = resolve_with_lan_check(
                host,
                || Err(io::ErrorKind::PermissionDenied.into()),
                || unreachable!("a denied host reached the resolver"),
            );
            assert_eq!(
                denied.err().map(|error| error.kind()),
                Some(io::ErrorKind::PermissionDenied)
            );
        }
        let allowed = resolve_with_lan_check("printer.local.", || Ok(()), || Ok(true))?;
        assert!(allowed);
        for host in ["printer.example", "local.example", "local", "127.0.0.1"] {
            assert!(resolve_with_lan_check(
                host,
                || unreachable!("not a .local name"),
                || Ok(true)
            )?);
        }
        Ok(())
    }

    #[test]
    fn bound_lan_uses_the_selected_interface_prefix() -> Result<(), std::net::AddrParseError> {
        let binding = NetworkBinding {
            interface_index: Some(5),
            ..Default::default()
        };
        let links = [
            Interface {
                binding: NetworkBinding {
                    interface_index: Some(5),
                    local_ip: Some("192.168.10.1".parse()?),
                    ..Default::default()
                },
                kind: InterfaceKind::Wifi,
                prefix_len: 24,
                broadcast: None,
                gateway: None,
            },
            Interface {
                binding: NetworkBinding {
                    interface_index: Some(6),
                    local_ip: Some("10.0.0.1".parse()?),
                    ..Default::default()
                },
                kind: InterfaceKind::Ethernet,
                prefix_len: 24,
                broadcast: None,
                gateway: None,
            },
        ];
        for peer in ["192.168.10.8", "::ffff:192.168.10.8"] {
            assert!(bound_lan_peer(peer.parse()?, &binding, &links));
        }
        for peer in ["8.8.8.8", "10.0.0.8", "192.168.11.8"] {
            assert!(!bound_lan_peer(peer.parse()?, &binding, &links));
        }
        Ok(())
    }
}
