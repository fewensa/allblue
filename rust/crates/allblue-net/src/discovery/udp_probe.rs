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
mod tests {
    use super::*;
    use crate::discovery::{
        interfaces::InterfaceKind,
        provider::{NetDiscoverySink, Scan},
    };
    use crate::{NetDetail, UdpProbeSpec};
    use allblue_core::Error;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    struct TestSink(Mutex<Vec<NetDetail>>);
    impl TestSink {
        fn new() -> Arc<Self> {
            Arc::new(Self(Mutex::new(Vec::new())))
        }
        fn items(&self) -> Vec<NetDetail> {
            self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
        }
    }
    impl NetDiscoverySink for TestSink {
        fn found(&self, detail: NetDetail) {
            self.0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(detail);
        }
        fn report_error(&self, _error: Error) {}
    }

    type SendFn = Box<dyn FnMut(&[u8], SocketAddr) -> io::Result<usize>>;

    struct MockSocket {
        on_send: Mutex<SendFn>,
        sent: Mutex<Vec<(Vec<u8>, SocketAddr)>>,
        incoming: Mutex<VecDeque<(Vec<u8>, SocketAddr)>>,
    }

    impl MockSocket {
        fn new<F>(f: F) -> Self
        where
            F: FnMut(&[u8], SocketAddr) -> io::Result<usize> + 'static,
        {
            Self {
                on_send: Mutex::new(Box::new(f)),
                sent: Mutex::new(Vec::new()),
                incoming: Mutex::new(VecDeque::new()),
            }
        }
        fn push_incoming(&self, payload: &[u8], peer: SocketAddr) {
            self.incoming
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push_back((payload.to_vec(), peer));
        }
        fn sent(&self) -> Vec<(Vec<u8>, SocketAddr)> {
            self.sent.lock().unwrap_or_else(|p| p.into_inner()).clone()
        }
    }

    impl ProbeSocket for MockSocket {
        fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize> {
            self.sent
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((buf.to_vec(), addr));
            (self.on_send.lock().unwrap_or_else(|p| p.into_inner()))(buf, addr)
        }
        fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
            match self
                .incoming
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop_front()
            {
                Some((data, peer)) => {
                    let n = data.len().min(buf.len());
                    buf[..n].copy_from_slice(&data[..n]);
                    Ok((n, peer))
                }
                None => Err(io::Error::from(io::ErrorKind::WouldBlock)),
            }
        }
    }

    fn unreachable_error() -> io::Error {
        #[cfg(unix)]
        {
            io::Error::from_raw_os_error(libc::EHOSTUNREACH)
        }
        #[cfg(windows)]
        {
            io::Error::from_raw_os_error(windows_sys::Win32::Networking::WinSock::WSAEHOSTUNREACH)
        }
        #[cfg(not(any(unix, windows)))]
        {
            io::Error::new(io::ErrorKind::HostUnreachable, "host unreachable")
        }
    }

    fn make_request(
        targets: Vec<SocketAddr>,
        due: Instant,
        interval: Duration,
        expires: Option<Instant>,
        payload: &[u8],
        unicast: bool,
    ) -> Request {
        Request {
            targets,
            next: 0,
            due,
            expires,
            payload: payload.to_vec(),
            interval,
            unicast,
            state: SendState::Pending,
        }
    }

    fn loopback_binding() -> NetworkBinding {
        NetworkBinding {
            local_ip: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            interface_index: Some(1),
            ..Default::default()
        }
    }

    #[test]
    fn classify_send_error_covers_unreachable_transient_and_fatal() {
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::WouldBlock)),
            SendErrorKind::Transient
        );
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::AddrNotAvailable)),
            SendErrorKind::Unreachable
        );
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::HostUnreachable)),
            SendErrorKind::Unreachable
        );
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::NetworkUnreachable)),
            SendErrorKind::Unreachable
        );
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::PermissionDenied)),
            SendErrorKind::Fatal
        );
        assert_eq!(
            classify_send_error(&io::Error::from(io::ErrorKind::InvalidInput)),
            SendErrorKind::Fatal
        );
        #[cfg(unix)]
        {
            for code in [
                libc::EHOSTUNREACH,
                libc::ENETUNREACH,
                libc::EHOSTDOWN,
                libc::EADDRNOTAVAIL,
            ] {
                assert_eq!(
                    classify_send_error(&io::Error::from_raw_os_error(code)),
                    SendErrorKind::Unreachable
                );
            }
            assert_eq!(
                classify_send_error(&io::Error::from_raw_os_error(libc::ENOBUFS)),
                SendErrorKind::Transient
            );
            assert_eq!(
                classify_send_error(&io::Error::from_raw_os_error(libc::EACCES)),
                SendErrorKind::Fatal
            );
        }
    }

    #[test]
    fn unreachable_target_isolated_while_healthy_target_continues() -> io::Result<()> {
        let bad = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9000);
        let good = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000);
        let now = Instant::now();
        let interval = Duration::from_secs(1);

        let socket = MockSocket::new(move |buf, addr| {
            if addr == bad {
                Err(unreachable_error())
            } else {
                Ok(buf.len())
            }
        });

        let mut probes = vec![Probe {
            socket,
            requests: vec![
                make_request(vec![bad], now, interval, None, b"probe", true),
                make_request(
                    vec![good],
                    now + STAGGER_STEP,
                    interval,
                    None,
                    b"probe",
                    true,
                ),
            ],
            bind: loopback_binding(),
            response_port: 9001,
            last_error: None,
        }];

        let sink = TestSink::new();
        let scan = Scan::test_scan(sink.clone());

        // First step: bad target fails, good target is still staggered -> scan stays alive.
        step_all_at(&mut probes, &scan, now)?;
        assert_eq!(probes[0].requests[0].state, SendState::Failed);
        assert_eq!(probes[0].requests[0].due, now + interval);
        assert_eq!(probes[0].requests[1].state, SendState::Pending);
        assert!(sink.items().is_empty());

        // Second step: good target sends and receives response.
        probes[0].socket.push_incoming(b"pong", good);
        step_all_at(&mut probes, &scan, now + STAGGER_STEP)?;
        assert_eq!(probes[0].requests[1].state, SendState::Succeeded);
        let items = sink.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].host, "127.0.0.1");
        assert_eq!(items[0].raw_probe_response, b"pong");
        Ok(())
    }

    #[test]
    fn single_target_unreachable_fails_scan() {
        let bad = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9000);
        let now = Instant::now();
        let socket = MockSocket::new(move |_, _| Err(unreachable_error()));
        let mut probes = vec![Probe {
            socket,
            requests: vec![make_request(
                vec![bad],
                now,
                Duration::from_secs(1),
                None,
                b"probe",
                true,
            )],
            bind: loopback_binding(),
            response_port: 0,
            last_error: None,
        }];
        let scan = Scan::test_scan(TestSink::new());
        let err = step_all_at(&mut probes, &scan, now).err();
        assert!(err.is_some());
        assert_eq!(
            err.as_ref().map(classify_send_error),
            Some(SendErrorKind::Unreachable)
        );
    }

    #[test]
    fn all_targets_unreachable_fails_only_after_all_attempted() -> io::Result<()> {
        let bad1 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9000);
        let bad2 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)), 9000);
        let now = Instant::now();
        let socket = MockSocket::new(move |_, _| Err(unreachable_error()));
        let mut probes = vec![Probe {
            socket,
            requests: vec![
                make_request(vec![bad1], now, Duration::from_secs(1), None, b"p", true),
                make_request(
                    vec![bad2],
                    now + STAGGER_STEP,
                    Duration::from_secs(1),
                    None,
                    b"p",
                    true,
                ),
            ],
            bind: loopback_binding(),
            response_port: 9001,
            last_error: None,
        }];
        let scan = Scan::test_scan(TestSink::new());

        step_all_at(&mut probes, &scan, now)?;
        let err = step_all_at(&mut probes, &scan, now + STAGGER_STEP).err();
        assert!(err.is_some());
        assert_eq!(
            err.as_ref().map(classify_send_error),
            Some(SendErrorKind::Unreachable)
        );
        Ok(())
    }

    #[test]
    fn permission_denied_fails_immediately_even_with_healthy_target() {
        let denied = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9000);
        let good = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000);
        let now = Instant::now();
        let socket = MockSocket::new(move |buf, addr| {
            if addr == denied {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                Ok(buf.len())
            }
        });
        let mut probes = vec![Probe {
            socket,
            requests: vec![
                make_request(vec![denied], now, Duration::from_secs(1), None, b"p", true),
                make_request(vec![good], now, Duration::from_secs(1), None, b"p", true),
            ],
            bind: loopback_binding(),
            response_port: 9001,
            last_error: None,
        }];
        let scan = Scan::test_scan(TestSink::new());
        let err = step_all_at(&mut probes, &scan, now).err();
        assert_eq!(err.map(|e| e.kind()), Some(io::ErrorKind::PermissionDenied));
    }

    #[test]
    fn host_sweep_skips_unreachable_and_retries_transient() -> io::Result<()> {
        let t0 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9000);
        let t1 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)), 9000);
        let now = Instant::now();
        let interval = Duration::from_millis(50);
        let mut t1_attempts = 0usize;
        let socket = MockSocket::new(move |buf, addr| {
            if addr == t0 {
                Err(unreachable_error())
            } else {
                t1_attempts += 1;
                if t1_attempts == 1 {
                    Err(io::Error::from(io::ErrorKind::WouldBlock))
                } else {
                    Ok(buf.len())
                }
            }
        });
        let mut probes = vec![Probe {
            socket,
            requests: vec![make_request(
                vec![t0, t1],
                now,
                interval,
                Some(now + Duration::from_secs(30)),
                b"sweep",
                true,
            )],
            bind: loopback_binding(),
            response_port: 0,
            last_error: None,
        }];
        let scan = Scan::test_scan(TestSink::new());

        // t0 unreachable -> next advances to 1, state stays Pending.
        step_all_at(&mut probes, &scan, now)?;
        assert_eq!(probes[0].requests[0].next, 1);
        assert_eq!(probes[0].requests[0].state, SendState::Pending);

        // t1 WouldBlock -> next stays 1 so t1 is retried.
        step_all_at(&mut probes, &scan, now + interval)?;
        assert_eq!(probes[0].requests[0].next, 1);
        assert_eq!(probes[0].requests[0].state, SendState::Pending);

        // t1 retry succeeds -> next advances to 2, state Succeeded.
        step_all_at(&mut probes, &scan, now + interval * 2)?;
        assert_eq!(probes[0].requests[0].next, 2);
        assert_eq!(probes[0].requests[0].state, SendState::Succeeded);
        assert_eq!(probes[0].socket.sent().len(), 3);
        Ok(())
    }

    #[test]
    fn prepare_deduplicates_shared_probe_and_staggers_zero_delay_requests() -> io::Result<()> {
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let link = Interface {
            binding: loopback_binding(),
            kind: InterfaceKind::Loopback,
            prefix_len: 8,
            broadcast: Some(Ipv4Addr::new(127, 255, 255, 255)),
            gateway: None,
        };
        let cfg = NetDiscoveryConfig {
            udp_probes: vec![
                UdpProbeSpec {
                    port: 9000,
                    payload: b"q".to_vec(),
                    target: UdpProbeTarget::Unicast("127.255.255.255".into()),
                    start_after: Duration::from_millis(50),
                    interval: Duration::from_secs(2),
                    response_port: Some(port),
                },
                UdpProbeSpec {
                    port: 9000,
                    payload: b"q".to_vec(),
                    target: UdpProbeTarget::SubnetBroadcast,
                    start_after: Duration::ZERO,
                    interval: Duration::from_millis(500),
                    response_port: Some(port),
                },
                UdpProbeSpec {
                    port: 9000,
                    payload: b"q".to_vec(),
                    target: UdpProbeTarget::Unicast("127.0.0.1".into()),
                    start_after: Duration::ZERO,
                    interval: Duration::from_secs(1),
                    response_port: Some(port),
                },
                UdpProbeSpec {
                    port: 9000,
                    payload: b"other".to_vec(),
                    target: UdpProbeTarget::Unicast("127.0.0.1".into()),
                    start_after: Duration::ZERO,
                    interval: Duration::from_secs(1),
                    response_port: Some(port),
                },
            ],
            ..Default::default()
        };

        let probes = prepare(&cfg, &[link])?;
        assert_eq!(probes.len(), 1);
        let reqs = &probes[0].requests;
        assert_eq!(reqs.len(), 3);

        // First request is merged from Unicast + SubnetBroadcast.
        assert_eq!(
            reqs[0].targets,
            vec![SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(127, 255, 255, 255)),
                9000
            )]
        );
        assert_eq!(reqs[0].interval, Duration::from_millis(500));
        assert!(!reqs[0].unicast);

        // Zero-delay requests are staggered by 20ms each.
        assert_eq!(
            reqs[1].due.saturating_duration_since(reqs[0].due),
            STAGGER_STEP
        );
        assert_eq!(
            reqs[2].due.saturating_duration_since(reqs[0].due),
            STAGGER_STEP * 2
        );
        Ok(())
    }

    #[test]
    fn stagger_caps_at_100ms_and_preserves_nonzero_delay() -> io::Result<()> {
        let now = Instant::now();
        let target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000);
        let mut reqs: Vec<Request> = (0..7)
            .map(|i| make_request(vec![target], now, Duration::from_secs(1), None, &[i], true))
            .collect();
        reqs.push(make_request(
            vec![target],
            now + Duration::from_millis(250),
            Duration::from_secs(1),
            None,
            &[99],
            true,
        ));

        stagger_zero_delay_requests(&mut reqs, now)?;
        let offsets: Vec<u128> = reqs
            .iter()
            .map(|r| r.due.saturating_duration_since(now).as_millis())
            .collect();
        assert_eq!(offsets, vec![0, 20, 40, 60, 80, 100, 100, 250]);
        Ok(())
    }
}
