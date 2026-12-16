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
