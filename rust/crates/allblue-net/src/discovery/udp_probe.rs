use super::{
    interfaces::Interface,
    provider::{detail, Scan},
};
use crate::{socket_sys, NetDiscoveryConfig, NetProtocol, NetworkBinding, UdpProbeTarget};
use socket2::Type;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
const STAGGER_STEP: Duration = Duration::from_millis(20);
const STAGGER_MAX: Duration = Duration::from_millis(100);

pub(super) trait ProbeSocket {
    fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize>;
    fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)>;
}

impl ProbeSocket for UdpSocket {
    fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize> {
        UdpSocket::send_to(self, buf, addr)
    }
    fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        UdpSocket::recv_from(self, buf)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SendState {
    Pending,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SendErrorKind {
    Fatal,
    Unreachable,
    Transient,
}

fn classify_send_error(e: &io::Error) -> SendErrorKind {
    match e.kind() {
        io::ErrorKind::WouldBlock => return SendErrorKind::Transient,
        io::ErrorKind::AddrNotAvailable
        | io::ErrorKind::HostUnreachable
        | io::ErrorKind::NetworkUnreachable => return SendErrorKind::Unreachable,
        io::ErrorKind::PermissionDenied => return SendErrorKind::Fatal,
        _ => {}
    }
    #[cfg(unix)]
    if let Some(code) = e.raw_os_error() {
        if matches!(
            code,
            libc::EHOSTUNREACH | libc::ENETUNREACH | libc::EHOSTDOWN | libc::EADDRNOTAVAIL
        ) {
            return SendErrorKind::Unreachable;
        }
        if code == libc::ENOBUFS {
            return SendErrorKind::Transient;
        }
    }
    #[cfg(windows)]
    if let Some(code) = e.raw_os_error() {
        use windows_sys::Win32::Networking::WinSock::{
            WSAEADDRNOTAVAIL, WSAEHOSTDOWN, WSAEHOSTUNREACH, WSAENETUNREACH, WSAENOBUFS,
            WSAEWOULDBLOCK,
        };
        if matches!(
            code,
            WSAEHOSTUNREACH | WSAENETUNREACH | WSAEHOSTDOWN | WSAEADDRNOTAVAIL
        ) {
            return SendErrorKind::Unreachable;
        }
        if matches!(code, WSAEWOULDBLOCK | WSAENOBUFS) {
            return SendErrorKind::Transient;
        }
    }
    SendErrorKind::Fatal
}

pub(super) struct Probe<S = UdpSocket> {
    socket: S,
    requests: Vec<Request>,
    bind: NetworkBinding,
    response_port: u16,
    last_error: Option<io::Error>,
}
struct Request {
    targets: Vec<SocketAddr>,
    next: usize,
    due: Instant,
    expires: Option<Instant>,
    payload: Vec<u8>,
    interval: Duration,
    unicast: bool,
    state: SendState,
}
pub(super) fn prepare(cfg: &NetDiscoveryConfig, links: &[Interface]) -> io::Result<Vec<Probe>> {
    let mut out: Vec<Probe> = Vec::new();
    let now = Instant::now();
    for spec in &cfg.udp_probes {
        let start = now
            .checked_add(spec.start_after)
            .ok_or_else(|| socket_sys::invalid("Invalid probe delay"))?;
        let sweep = matches!(spec.target, UdpProbeTarget::HostSweep { .. });
        if sweep && spec.interval < Duration::from_millis(25) {
            return Err(socket_sys::invalid("Sweep interval must be at least 25ms"));
        }
        let expires = if sweep {
            Some(
                start
                    .checked_add(Duration::from_secs(30))
                    .ok_or_else(|| socket_sys::invalid("Invalid sweep delay"))?,
            )
        } else {
            None
        };
        if spec.interval.is_zero() || spec.payload.len() > 65507 {
            return Err(socket_sys::invalid(
                "Invalid probe interval or payload size",
            ));
        }
        for link in links {
            let addrs = match &spec.target {
                UdpProbeTarget::DirectedBroadcast(cidr) => vec![SocketAddr::new(
                    super::probe_targets::broadcast(cidr)?.into(),
                    spec.port,
                )],
                UdpProbeTarget::HostSweep { cidr, max_hosts } => {
                    super::probe_targets::sweep(cidr, *max_hosts)?
                        .into_iter()
                        .map(|ip| SocketAddr::new(ip.into(), spec.port))
                        .collect()
                }
                UdpProbeTarget::SubnetBroadcast => link
                    .broadcast
                    .map(|v| SocketAddr::new(v.into(), spec.port))
                    .into_iter()
                    .collect(),
                UdpProbeTarget::GlobalBroadcast => {
                    vec![SocketAddr::new(Ipv4Addr::BROADCAST.into(), spec.port)]
                }
                UdpProbeTarget::Multicast(host) | UdpProbeTarget::Unicast(host) => {
                    socket_sys::resolve_addresses(host, spec.port)?.collect()
                }
            };
            let groups = if sweep {
                vec![addrs]
            } else {
                addrs.into_iter().map(|addr| vec![addr]).collect()
            };
            for targets in groups {
                let Some(&dest) = targets.first() else {
                    continue;
                };
                if !link
                    .binding
                    .local_ip
                    .is_some_and(|v| v.is_ipv4() == dest.is_ipv4())
                {
                    continue;
                }
                let port = spec.response_port.unwrap_or(0);
                let request = Request {
                    targets,
                    next: 0,
                    due: start,
                    expires,
                    payload: spec.payload.clone(),
                    interval: spec.interval,
                    unicast: sweep || matches!(spec.target, UdpProbeTarget::Unicast(_)),
                    state: SendState::Pending,
                };
                if port != 0 {
                    if let Some(probe) = out
                        .iter_mut()
                        .find(|p| p.bind == link.binding && p.response_port == port)
                    {
                        configure(
                            &socket2::SockRef::from(&probe.socket),
                            &spec.target,
                            dest,
                            &link.binding,
                        )?;
                        merge_or_push_request(&mut probe.requests, request);
                        continue;
                    }
                }
                let s = socket_sys::bound_socket(
                    dest,
                    Type::DGRAM,
                    Some(&link.binding),
                    Some(port),
                    port != 0,
                )?;
                configure(&s, &spec.target, dest, &link.binding)?;
                out.push(Probe {
                    socket: s.into(),
                    response_port: port,
                    bind: link.binding.clone(),
                    requests: vec![request],
                    last_error: None,
                });
            }
        }
    }
    for probe in &mut out {
        stagger_zero_delay_requests(&mut probe.requests, now)?;
    }
    Ok(out)
}
fn merge_or_push_request(requests: &mut Vec<Request>, request: Request) {
    if let Some(existing) = requests
        .iter_mut()
        .find(|r| r.targets == request.targets && r.payload == request.payload)
    {
        existing.interval = existing.interval.min(request.interval);
        existing.due = existing.due.min(request.due);
        existing.unicast = existing.unicast && request.unicast;
        existing.expires = match (existing.expires, request.expires) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
        return;
    }
    requests.push(request);
}
fn stagger_zero_delay_requests(requests: &mut [Request], now: Instant) -> io::Result<()> {
    let mut zero_delay_index: u32 = 0;
    for r in requests.iter_mut() {
        if r.due == now {
            if zero_delay_index > 0 {
                let offset = STAGGER_STEP
                    .saturating_mul(zero_delay_index)
                    .min(STAGGER_MAX);
                r.due = r
                    .due
                    .checked_add(offset)
                    .ok_or_else(|| socket_sys::invalid("Invalid probe delay"))?;
                if let Some(expires) = r.expires {
                    r.expires = Some(
                        expires
                            .checked_add(offset)
                            .ok_or_else(|| socket_sys::invalid("Invalid sweep delay"))?,
                    );
                }
            }
            zero_delay_index = zero_delay_index.saturating_add(1);
        }
    }
    Ok(())
}
fn configure(
    s: &socket2::Socket,
    target: &UdpProbeTarget,
    dest: SocketAddr,
    binding: &NetworkBinding,
) -> io::Result<()> {
    match target {
        UdpProbeTarget::SubnetBroadcast
        | UdpProbeTarget::GlobalBroadcast
        | UdpProbeTarget::DirectedBroadcast(_) => s.set_broadcast(true)?,
        UdpProbeTarget::Multicast(_) if !dest.ip().is_multicast() => {
            return Err(socket_sys::invalid("Expected a multicast address"))
        }
        UdpProbeTarget::Multicast(_) => match binding.local_ip {
            Some(IpAddr::V4(v)) => s.set_multicast_if_v4(&v)?,
            _ => s.set_multicast_if_v6(binding.interface_index.unwrap_or(0))?,
        },
        _ => {}
    }
    Ok(())
}
pub(super) fn step_all<S: ProbeSocket>(probes: &mut [Probe<S>], scan: &Scan) -> io::Result<()> {
    step_all_at(probes, scan, Instant::now())
}
fn step_all_at<S: ProbeSocket>(
    probes: &mut [Probe<S>],
    scan: &Scan,
    now: Instant,
) -> io::Result<()> {
    for probe in probes.iter_mut() {
        probe.step_at(scan, now)?;
    }
    if scan.udp_running()
        && probes.iter().any(|p| !p.requests.is_empty())
        && probes
            .iter()
            .flat_map(|p| p.requests.iter())
            .all(|r| r.state == SendState::Failed)
    {
        let err = probes
            .iter_mut()
            .find_map(|p| p.last_error.take())
            .unwrap_or_else(|| io::Error::other("All UDP probe targets failed"));
        return Err(err);
    }
    Ok(())
}
impl<S: ProbeSocket> Probe<S> {
    pub(super) fn active(&self) -> bool {
        !self.requests.is_empty()
    }
    fn step_at(&mut self, scan: &Scan, now: Instant) -> io::Result<()> {
        self.requests.retain(|r| r.expires.is_none_or(|t| now < t));
        for r in &mut self.requests {
            if !scan.udp_running() {
                break;
            }
            if now >= r.due && (r.expires.is_none() || r.next < r.targets.len()) {
                let target = r.targets[r.next % r.targets.len()];
                match self.socket.send_to(&r.payload, target) {
                    Ok(_) => {
                        r.state = SendState::Succeeded;
                        r.next = if r.expires.is_some() { r.next + 1 } else { 1 };
                        r.due = now
                            .checked_add(r.interval)
                            .ok_or_else(|| socket_sys::invalid("Invalid probe interval"))?;
                    }
                    Err(e) => match classify_send_error(&e) {
                        SendErrorKind::Fatal => return Err(e),
                        SendErrorKind::Unreachable => {
                            self.last_error = Some(e);
                            if r.expires.is_some() {
                                r.next += 1;
                                if r.next >= r.targets.len() && r.state != SendState::Succeeded {
                                    r.state = SendState::Failed;
                                }
                            } else {
                                r.state = SendState::Failed;
                            }
                            r.due = now
                                .checked_add(r.interval)
                                .ok_or_else(|| socket_sys::invalid("Invalid probe interval"))?;
                        }
                        SendErrorKind::Transient => {
                            r.due = now
                                .checked_add(r.interval)
                                .ok_or_else(|| socket_sys::invalid("Invalid probe interval"))?;
                        }
                    },
                }
            }
        }
        let mut buf = [0; 65535];
        for _ in 0..16 {
            if !scan.udp_running() {
                break;
            }
            match self.socket.recv_from(&mut buf) {
                Ok((n, peer))
                    if self.requests.iter().any(|r| {
                        r.next > 0
                            && (!r.unicast
                                || r.targets[..r.next]
                                    .iter()
                                    .any(|dest| peer.ip() == dest.ip()))
                    }) =>
                {
                    let mut d = detail(peer, NetProtocol::Udp, &self.bind);
                    d.raw_probe_response = buf[..n].to_vec();
                    scan.emit(d)
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "udp_probe_tests.rs"]
mod tests;
