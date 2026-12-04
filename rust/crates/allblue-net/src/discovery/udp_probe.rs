use super::{
    interfaces::Interface,
    provider::{detail, Scan},
};
use crate::{socket_sys, NetDiscoveryConfig, NetProtocol, NetworkBinding, UdpProbeTarget};
use socket2::Type;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    time::{Duration, Instant},
};
pub(super) struct Probe {
    socket: UdpSocket,
    requests: Vec<Request>,
    bind: NetworkBinding,
    response_port: u16,
}
struct Request {
    targets: Vec<SocketAddr>,
    next: usize,
    due: Instant,
    expires: Option<Instant>,
    payload: Vec<u8>,
    interval: Duration,
    unicast: bool,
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
                    (host.as_str(), spec.port).to_socket_addrs()?.collect()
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
                        probe.requests.push(request);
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
                });
            }
        }
    }
    Ok(out)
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
impl Probe {
    pub(super) fn active(&self) -> bool {
        !self.requests.is_empty()
    }
    pub(super) fn step(&mut self, scan: &Scan) -> io::Result<()> {
        let now = Instant::now();
        self.requests.retain(|r| r.expires.is_none_or(|t| now < t));
        for r in &mut self.requests {
            if !scan.udp_running() {
                break;
            }
            if now >= r.due && (r.expires.is_none() || r.next < r.targets.len()) {
                self.socket
                    .send_to(&r.payload, r.targets[r.next % r.targets.len()])?;
                r.next = if r.expires.is_some() { r.next + 1 } else { 1 };
                r.due = now
                    .checked_add(r.interval)
                    .ok_or_else(|| socket_sys::invalid("Invalid probe interval"))?;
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
