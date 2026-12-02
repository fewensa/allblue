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
    dest: SocketAddr,
    bind: NetworkBinding,
    payload: Vec<u8>,
    interval: Duration,
    sent: Option<Instant>,
    unicast: bool,
}
pub(super) fn prepare(cfg: &NetDiscoveryConfig, links: &[Interface]) -> io::Result<Vec<Probe>> {
    let mut out = Vec::new();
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
                let s = socket_sys::socket(
                    dest,
                    Type::DGRAM,
                    Some(&link.binding),
                    Some(spec.response_port.unwrap_or(0)),
                )?;
                match &spec.target {
                    UdpProbeTarget::SubnetBroadcast | UdpProbeTarget::GlobalBroadcast => {
                        s.set_broadcast(true)?
                    }
                    UdpProbeTarget::Multicast(_) if !dest.ip().is_multicast() => {
                        return Err(socket_sys::invalid("Expected a multicast address"))
                    }
                    UdpProbeTarget::Multicast(_) => match link.binding.local_ip {
                        Some(IpAddr::V4(v)) => s.set_multicast_if_v4(&v)?,
                        _ => s.set_multicast_if_v6(link.binding.interface_index.unwrap_or(0))?,
                    },
                    _ => {}
                }
                out.push(Probe {
                    socket: s.into(),
                    dest,
                    bind: link.binding.clone(),
                    payload: spec.payload.clone(),
                    interval: spec.interval,
                    sent: None,
                    unicast: matches!(spec.target, UdpProbeTarget::Unicast(_)),
                });
            }
        }
    }
    Ok(out)
}
impl Probe {
    pub(super) fn step(&mut self, scan: &Scan) -> io::Result<()> {
        if self.sent.is_none_or(|t| t.elapsed() >= self.interval) {
            self.socket.send_to(&self.payload, self.dest)?;
            self.sent = Some(Instant::now());
        }
        let mut buf = [0; 65535];
        for _ in 0..16 {
            match self.socket.recv_from(&mut buf) {
                Ok((n, peer)) if !self.unicast || peer.ip() == self.dest.ip() => {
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
