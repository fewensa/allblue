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
    dest: SocketAddr,
    payload: Vec<u8>,
    interval: Duration,
    sent: Option<Instant>,
    unicast: bool,
}
pub(super) fn prepare(cfg: &NetDiscoveryConfig, links: &[Interface]) -> io::Result<Vec<Probe>> {
    let mut out: Vec<Probe> = Vec::new();
    for spec in &cfg.udp_probes {
        if spec.interval.is_zero() || spec.payload.len() > 65507 {
            return Err(socket_sys::invalid(
                "Invalid probe interval or payload size",
            ));
        }
        for link in links {
            let addrs = match &spec.target {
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
            for dest in addrs {
                if !link
                    .binding
                    .local_ip
                    .is_some_and(|v| v.is_ipv4() == dest.is_ipv4())
                {
                    continue;
                }
                let port = spec.response_port.unwrap_or(0);
                let request = Request {
                    dest,
                    payload: spec.payload.clone(),
                    interval: spec.interval,
                    sent: None,
                    unicast: matches!(spec.target, UdpProbeTarget::Unicast(_)),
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
        UdpProbeTarget::SubnetBroadcast | UdpProbeTarget::GlobalBroadcast => {
            s.set_broadcast(true)?
        }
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
    pub(super) fn step(&mut self, scan: &Scan) -> io::Result<()> {
        for r in &mut self.requests {
            if r.sent.is_none_or(|t| t.elapsed() >= r.interval) {
                self.socket.send_to(&r.payload, r.dest)?;
                r.sent = Some(Instant::now());
            }
        }
        let mut buf = [0; 65535];
        for _ in 0..16 {
            match self.socket.recv_from(&mut buf) {
                Ok((n, peer))
                    if self
                        .requests
                        .iter()
                        .any(|r| !r.unicast || peer.ip() == r.dest.ip()) =>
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
