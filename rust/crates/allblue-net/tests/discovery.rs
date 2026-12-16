use allblue_core::{ALLBlueDevice, DeviceDetail, DiscoverySink, Error, NetProtocol};
use allblue_net::{
    NetDiscoveryConfig, NetDiscoveryProvider, NetworkBinding, UdpProbeSpec, UdpProbeTarget,
};
use std::{
    net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket},
    sync::{mpsc, Arc},
    time::Duration,
};

struct Sink(mpsc::Sender<Result<ALLBlueDevice, Error>>);
impl DiscoverySink for Sink {
    fn push_device(&self, d: ALLBlueDevice) {
        let _ = self.0.send(Ok(d));
    }
    fn report_error(&self, e: Error) {
        let _ = self.0.send(Err(e));
    }
}
const TIME: Duration = Duration::from_secs(3);
fn config() -> NetDiscoveryConfig {
    NetDiscoveryConfig {
        bind: Some(NetworkBinding {
            local_ip: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            ..Default::default()
        }),
        ..Default::default()
    }
}
#[test]
fn parameterized_discovery() -> Result<(), Box<dyn std::error::Error>> {
    let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    peer.set_read_timeout(Some(TIME))?;
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut cfg = config();
    cfg.tcp_candidates
        .push(("127.0.0.1".into(), tcp.local_addr()?.port()));
    cfg.udp_probes.push(UdpProbeSpec {
        port: peer.local_addr()?.port(),
        payload: b"app-query".to_vec(),
        target: UdpProbeTarget::Unicast("127.0.0.1".into()),
        start_after: Duration::ZERO,
        interval: TIME,
        response_port: None,
    });
    let (tx, rx) = mpsc::channel();
    let session = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx)))?;
    let mut b = [0; 32];
    let (n, addr) = peer.recv_from(&mut b)?;
    assert_eq!(&b[..n], b"app-query");
    peer.send_to(b"\0binary\xff", addr)?;
    let (mut stream, mut datagram) = (false, false);
    for _ in 0..2 {
        let d = rx.recv_timeout(TIME)??;
        let DeviceDetail::Net(n) = d.detail else {
            panic!("missing network detail")
        };
        assert!(n.interface_index.is_some());
        assert_eq!(n.host, "127.0.0.1");
        match n.protocol {
            NetProtocol::Tcp => {
                stream = true;
                assert_eq!(n.port, tcp.local_addr()?.port())
            }
            NetProtocol::Udp => {
                datagram = true;
                assert_eq!(n.raw_probe_response, b"\0binary\xff")
            }
        }
    }
    assert!(stream && datagram);
    session.stop();
    Ok(())
}
#[cfg(not(target_os = "ios"))]
fn name(value: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for label in value.split('.') {
        b.push(label.len() as u8);
        b.extend(label.bytes())
    }
    b.push(0);
    b
}
#[cfg(not(target_os = "ios"))]
fn record(buf: &mut Vec<u8>, name: &[u8], kind: u16, body: &[u8]) {
    buf.extend(name);
    buf.extend(kind.to_be_bytes());
    buf.extend(1u16.to_be_bytes());
    buf.extend(60u32.to_be_bytes());
    buf.extend((body.len() as u16).to_be_bytes());
    buf.extend(body);
}
#[cfg(not(target_os = "ios"))]
#[test]
fn dns_sd_resolves_after_accepted_udp() -> Result<(), Box<dyn std::error::Error>> {
    let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    peer.set_read_timeout(Some(TIME))?;
    let mut cfg = config();
    cfg.mdns_service_types.push("_pdl-datastream._tcp".into());
    cfg.mdns_destination = Some(peer.local_addr()?);
    let probe_peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    probe_peer.set_read_timeout(Some(TIME))?;
    cfg.stop_udp_on_first_match = true;
    cfg.udp_probes.push(UdpProbeSpec {
        port: probe_peer.local_addr()?.port(),
        payload: vec![1],
        target: UdpProbeTarget::Unicast("127.0.0.1".into()),
        start_after: Duration::ZERO,
        interval: TIME,
        response_port: None,
    });
    let (tx, rx) = mpsc::channel();
    let session = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx)))?;
    let mut buf = [0; 512];
    let (_, source) = probe_peer.recv_from(&mut buf)?;
    probe_peer.send_to(b"accepted", source)?;
    let DeviceDetail::Net(detail) = rx.recv_timeout(TIME)??.detail else {
        panic!("missing UDP detail")
    };
    assert_eq!(detail.raw_probe_response, b"accepted");
    let (n, from) = peer.recv_from(&mut buf)?;
    assert_eq!(&buf[12..n - 4], name("_pdl-datastream._tcp.local"));
    let mut reply = buf[..n].to_vec();
    reply[2] = 0x84;
    reply[7] = 3;
    let mut instance = b"\x0aFront Desk".to_vec();
    instance.extend([0xc0, 12]);
    let owner = name("Front Desk._pdl-datastream._tcp.local");
    let host = name("device.local");
    record(&mut reply, &[0xc0, 12], 12, &instance);
    let mut srv = vec![0; 4];
    srv.extend(peer.local_addr()?.port().to_be_bytes());
    srv.extend(&host);
    record(&mut reply, &owner, 33, &srv);
    record(&mut reply, &host, 1, &[127, 0, 0, 1]);
    peer.send_to(&reply, from)?;
    // Reply to the follow-up TXT question only after the address has been cached.
    let deadline = std::time::Instant::now() + TIME;
    loop {
        peer.set_read_timeout(Some(
            deadline.saturating_duration_since(std::time::Instant::now()),
        ))?;
        let (n, _) = peer.recv_from(&mut buf)?;
        if n >= 16 && buf[n - 4..n - 2] == 16u16.to_be_bytes() {
            break;
        }
    }
    assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    let mut txt = vec![0; 12];
    txt[2] = 0x84;
    txt[7] = 1;
    record(&mut txt, &owner, 16, &[4, b'i', b'd', b'=', 0xff]);
    peer.send_to(&txt, from)?;
    let d = rx.recv_timeout(TIME)??;
    let DeviceDetail::Net(n) = d.detail else {
        panic!("missing DNS-SD detail")
    };
    assert_eq!(d.name.as_deref(), Some("Front Desk"));
    assert_eq!(n.service_instance_name.as_deref(), Some("Front Desk"));
    assert_eq!(n.hostname.as_deref(), Some("device.local"));
    assert_eq!(n.service_type.as_deref(), Some("_pdl-datastream._tcp"));
    assert_eq!(n.port, peer.local_addr()?.port());
    assert_eq!(n.txt_records, vec![("id".into(), vec![0xff])]);
    session.stop();
    Ok(())
}

#[test]
fn shared_response_port_preserves_multi_datagram_responses(
) -> Result<(), Box<dyn std::error::Error>> {
    for deduplicate in [true, false] {
        let local = (Ipv4Addr::LOCALHOST, 0);
        let peer = UdpSocket::bind(local)?;
        peer.set_read_timeout(Some(TIME))?;
        let port = UdpSocket::bind(local)?.local_addr()?.port();
        let mut cfg = config();
        cfg.deduplicate_responses = deduplicate;
        for payload in [1, 2] {
            cfg.udp_probes.push(UdpProbeSpec {
                port: peer.local_addr()?.port(),
                payload: vec![payload],
                target: UdpProbeTarget::Unicast("127.0.0.1".into()),
                start_after: Duration::ZERO,
                interval: TIME,
                response_port: Some(port),
            });
        }
        let (tx, rx) = mpsc::channel();
        let session = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx)))?;
        for request in [1u8, 2] {
            let mut query = [0];
            let (n, from) = peer.recv_from(&mut query)?;
            assert_eq!((n, query[0], from.port()), (1, request, port));
        }
        for bytes in [&[0][..], &[0], &[1, 2]] {
            peer.send_to(bytes, (Ipv4Addr::LOCALHOST, port))?;
        }
        let expected = if deduplicate {
            vec![vec![0], vec![1, 2]]
        } else {
            vec![vec![0], vec![0], vec![1, 2]]
        };
        for data in expected {
            let DeviceDetail::Net(detail) = rx.recv_timeout(TIME)??.detail else {
                panic!("missing response")
            };
            assert_eq!(detail.raw_probe_response, data);
        }
        session.stop();
    }
    Ok(())
}

#[test]
fn shared_response_port_deduplicates_and_staggers_zero_delay_probes(
) -> Result<(), Box<dyn std::error::Error>> {
    let local = (Ipv4Addr::LOCALHOST, 0);
    let peer = UdpSocket::bind(local)?;
    peer.set_read_timeout(Some(Duration::from_millis(250)))?;
    let port = UdpSocket::bind(local)?.local_addr()?.port();
    let mut cfg = config();
    // Duplicate (dest, payload) entries on the same shared response_port should send once.
    for interval in [Duration::from_secs(5), Duration::from_secs(2)] {
        cfg.udp_probes.push(UdpProbeSpec {
            port: peer.local_addr()?.port(),
            payload: b"dup".to_vec(),
            target: UdpProbeTarget::Unicast("127.0.0.1".into()),
            start_after: Duration::ZERO,
            interval,
            response_port: Some(port),
        });
    }
    // Distinct payloads on the same shared response_port should be staggered in order.
    for payload in [&b"p2"[..], &b"p3"[..]] {
        cfg.udp_probes.push(UdpProbeSpec {
            port: peer.local_addr()?.port(),
            payload: payload.to_vec(),
            target: UdpProbeTarget::Unicast("127.0.0.1".into()),
            start_after: Duration::ZERO,
            interval: Duration::from_secs(5),
            response_port: Some(port),
        });
    }
    let (tx, _rx) = mpsc::channel();
    let session = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx)))?;
    let mut received = Vec::new();
    let mut times = Vec::new();
    let mut buf = [0u8; 16];
    for _ in 0..3 {
        let (n, from) = peer.recv_from(&mut buf)?;
        assert_eq!(from.port(), port);
        received.push(buf[..n].to_vec());
        times.push(std::time::Instant::now());
    }
    assert_eq!(
        received,
        vec![b"dup".to_vec(), b"p2".to_vec(), b"p3".to_vec()]
    );
    // Third zero-delay probe is staggered by 40ms relative to the first.
    assert!(times[2].saturating_duration_since(times[0]) >= Duration::from_millis(30));
    // No duplicate fourth datagram arrives within the read timeout.
    assert!(peer.recv_from(&mut buf).is_err());
    session.stop();
    Ok(())
}

#[cfg(target_os = "ios")]
#[test]
fn system_bonjour_owns_its_resolver_destination() -> Result<(), Box<dyn std::error::Error>> {
    let (tx, _) = mpsc::channel();
    let mut cfg = NetDiscoveryConfig::default();
    cfg.mdns_service_types.push("_printer._tcp".into());
    cfg.mdns_destination = Some("127.0.0.1:5353".parse()?);
    let error = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx))).err();
    assert_eq!(
        error.map(|e| e.code()),
        Some(allblue_core::ErrorCode::Unsupported)
    );
    Ok(())
}
