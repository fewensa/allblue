use super::{
    interfaces::Interface,
    provider::{detail, Scan},
};
#[path = "dns_wire.rs"]
mod wire;
use crate::{socket_sys, NetDiscoveryConfig, NetProtocol, NetworkBinding};
use socket2::Type;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};
use wire::{Record, Value};

pub(super) struct Browser {
    socket: UdpSocket,
    dest: SocketAddr,
    bind: NetworkBinding,
    services: Arc<[(String, String, NetProtocol)]>,
    cache: Vec<(Record, Instant)>,
    last: Option<Instant>,
}
fn service_port() -> io::Result<u16> {
    // The system services database supplies the registered multicast DNS port.
    static PORT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = PORT.lock().unwrap_or_else(|p| p.into_inner());
    #[cfg(unix)]
    use libc::getservbyname;
    #[cfg(windows)]
    use windows_sys::Win32::Networking::WinSock::getservbyname;
    // SAFETY: both arguments are terminated constants; copy the integer immediately.
    let p = unsafe { getservbyname(c"mdns".as_ptr().cast(), c"udp".as_ptr().cast()) };
    // SAFETY: the system returned either null or a valid service entry.
    unsafe { p.as_ref() }
        .map(|s| u16::from_be(s.s_port as u16))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Supply mdns_destination when the system lacks the mdns service",
            )
        })
}
pub(super) fn prepare(cfg: &NetDiscoveryConfig, links: &[Interface]) -> io::Result<Vec<Browser>> {
    if cfg.mdns_service_types.is_empty() {
        return Ok(Vec::new());
    }
    let mut services = Vec::new();
    for s in &cfg.mdns_service_types {
        let bare = s.trim_end_matches('.').trim_end_matches(".local");
        let full = format!("{bare}.local");
        let protocol = if bare.ends_with("._tcp") {
            NetProtocol::Tcp
        } else if bare.ends_with("._udp") {
            NetProtocol::Udp
        } else {
            return Err(socket_sys::invalid(
                "DNS-SD service requires a transport label",
            ));
        };
        wire::query(&full, wire::PTR)?;
        services.push((s.clone(), full, protocol));
    }
    let services: Arc<[_]> = services.into();
    let mut out = Vec::new();
    for link in links {
        let Some(ip) = link.binding.local_ip else {
            continue;
        };
        let dest = match cfg.mdns_destination {
            Some(addr) if addr.is_ipv4() == ip.is_ipv4() => addr,
            Some(_) => continue,
            None => match ip {
                IpAddr::V4(_) => {
                    SocketAddr::new(Ipv4Addr::new(224, 0, 0, 251).into(), service_port()?)
                }
                IpAddr::V6(_) => SocketAddr::V6(SocketAddrV6::new(
                    Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xfb),
                    service_port()?,
                    0,
                    link.binding.interface_index.unwrap_or(0),
                )),
            },
        };
        let s = socket_sys::socket(dest, Type::DGRAM, Some(&link.binding), Some(0))?;
        if dest.ip().is_multicast() {
            match ip {
                IpAddr::V4(v) => {
                    s.set_multicast_if_v4(&v)?;
                    s.set_multicast_ttl_v4(255)?
                }
                IpAddr::V6(_) => {
                    s.set_multicast_if_v6(link.binding.interface_index.unwrap_or(0))?;
                    s.set_multicast_hops_v6(255)?
                }
            }
        }
        out.push(Browser {
            socket: s.into(),
            dest,
            bind: link.binding.clone(),
            services: services.clone(),
            cache: Vec::new(),
            last: None,
        });
    }
    Ok(out)
}
fn instance_label<'a>(instance: &'a str, service: &str) -> Option<&'a str> {
    let (label, suffix) = instance.split_at_checked(instance.len().checked_sub(service.len())?)?;
    suffix
        .eq_ignore_ascii_case(service)
        .then(|| label.strip_suffix('.'))
        .flatten()
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
#[test]
fn ptr_instance_label() {
    assert_eq!(
        instance_label(
            "Front Desk._pdl-datastream._tcp.local",
            "_pdl-datastream._tcp.local"
        ),
        Some("Front Desk")
    );
}

impl Browser {
    fn ask(&self, name: &str, kind: u16) -> io::Result<()> {
        self.socket.send_to(&wire::query(name, kind)?, self.dest)?;
        Ok(())
    }
    fn resolve(&self, scan: &Scan, ask: bool) -> io::Result<()> {
        for (service, full, protocol) in self.services.iter() {
            if ask {
                self.ask(full, wire::PTR)?
            }
            for (ptr, _) in &self.cache {
                let Value::Ptr(instance) = &ptr.value else {
                    continue;
                };
                if !ptr.owner.eq_ignore_ascii_case(full) {
                    continue;
                }
                let mut srv = None;
                let mut txt = None;
                for (r, _) in &self.cache {
                    if !r.owner.eq_ignore_ascii_case(instance) {
                        continue;
                    }
                    match &r.value {
                        Value::Service(p, h) => srv = Some((*p, h)),
                        Value::Text(pairs) => txt = Some(pairs),
                        _ => {}
                    }
                }
                if ask && txt.is_none() {
                    self.ask(instance, wire::TXT)?
                }
                let Some((port, host)) = srv else {
                    if ask {
                        self.ask(instance, wire::SRV)?
                    }
                    continue;
                };
                let mut found = false;
                for (r, _) in &self.cache {
                    if let Value::Address(ip) = r.value {
                        if !r.owner.eq_ignore_ascii_case(host) {
                            continue;
                        }
                        found = true;
                        let Some(txt) = txt else { continue };
                        let mut n = detail(SocketAddr::new(ip, port), *protocol, &self.bind);
                        n.hostname = Some(host.clone());
                        n.service_instance_name = instance_label(instance, full).map(str::to_owned);
                        n.service_type = Some(service.clone());
                        n.txt_records = txt.clone();
                        scan.emit(n)
                    }
                }
                if ask && !found {
                    self.ask(host, wire::A)?;
                    self.ask(host, wire::AAAA)?
                }
            }
        }
        Ok(())
    }
    pub(super) fn step(&mut self, scan: &Scan) -> io::Result<()> {
        let mut buf = [0; 9000];
        let now = Instant::now();
        let mut changed = false;
        self.cache.retain(|(_, expire)| *expire > now);
        for _ in 0..16 {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from))
                    if from.port() == self.dest.port()
                        && (self.dest.ip().is_multicast() || from.ip() == self.dest.ip()) =>
                {
                    for r in wire::records(&buf[..n]).unwrap_or_default() {
                        self.cache.retain(|(old, _)| {
                            !(old.owner.eq_ignore_ascii_case(&r.owner) && old.value == r.value)
                        });
                        if r.ttl > 0 && self.cache.len() < 512 {
                            let expires = now + Duration::from_secs(u64::from(r.ttl));
                            self.cache.push((r, expires));
                            changed = true
                        }
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        let ask = self
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if ask {
            self.last = Some(now)
        }
        if ask || changed {
            self.resolve(scan, ask)?
        }
        Ok(())
    }
}
