use allblue_core::{ALLBlueDevice, DiscoverySink, Error};
use allblue_net::{
    NetDiscoveryConfig, NetDiscoveryProvider, NetworkBinding, UdpProbeSpec, UdpProbeTarget,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{mpsc, Arc};
use std::time::Duration;

struct Sink(mpsc::Sender<Result<Option<ALLBlueDevice>, Error>>);
impl DiscoverySink for Sink {
    fn push_device(&self, device: ALLBlueDevice) {
        let _ = self.0.send(Ok(Some(device)));
    }
    fn complete(&self) {
        let _ = self.0.send(Ok(None));
    }
    fn report_error(&self, err: Error) {
        let _ = self.0.send(Err(err));
    }
}

fn probe(port: u16, delay: u64, target: UdpProbeTarget) -> UdpProbeSpec {
    UdpProbeSpec {
        port,
        target,
        payload: vec![port as u8],
        interval: Duration::from_secs(3),
        response_port: None,
        start_after: Duration::from_millis(delay),
    }
}
fn local() -> NetworkBinding {
    NetworkBinding {
        local_ip: Some(Ipv4Addr::LOCALHOST.into()),
        ..Default::default()
    }
}
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn rejected_reply_keeps_fallback_armed_and_accepted_reply_cancels_later_sends() -> TestResult {
    let host = Ipv4Addr::LOCALHOST;
    let peers = [
        UdpSocket::bind((host, 0))?,
        UdpSocket::bind((host, 0))?,
        UdpSocket::bind((host, 0))?,
    ];
    for peer in &peers {
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    }
    let mut cfg = NetDiscoveryConfig {
        bind: Some(local()),
        stop_udp_on_first_match: true,
        ..Default::default()
    };
    for (peer, delay) in peers.iter().zip([0, 100, 550]) {
        cfg.udp_probes.push(probe(
            peer.local_addr()?.port(),
            delay,
            UdpProbeTarget::HostSweep {
                cidr: "127.0.0.1/32".into(),
                max_hosts: 1,
            },
        ));
    }
    let (tx, rx) = mpsc::channel();
    let filter = |d: &ALLBlueDevice| matches!(&d.detail, allblue_core::DeviceDetail::Net(n) if n.raw_probe_response == b"accepted");
    let session =
        NetDiscoveryProvider::start_filtered(cfg, Arc::new(Sink(tx)), Some(Arc::new(filter)))?;
    let read = |s: &UdpSocket| -> Result<SocketAddr, std::io::Error> {
        let (_, src) = s.recv_from(&mut [0; 16])?;
        assert_eq!(src.ip(), IpAddr::V4(host));
        Ok(src)
    };
    let src = read(&peers[0])?;
    peers[0].send_to(b"invalid", src)?;
    let next = read(&peers[1])?;
    peers[1].send_to(b"accepted", next)?;
    assert!(rx.recv_timeout(Duration::from_secs(2))??.is_some());
    assert!(rx.recv_timeout(Duration::from_secs(2))??.is_none());
    // Completion releases the receiver sockets even while the returned session is retained.
    let _reopened = UdpSocket::bind(next)?;
    peers[2].set_read_timeout(Some(Duration::from_millis(650)))?;
    let err = read(&peers[2])
        .err()
        .ok_or("later fallback unexpectedly sent")?;
    assert!(matches!(
        err.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ));
    session.stop();
    Ok(())
}

#[test]
fn enumerate_ipv4_then_cancel_before_first_probe() -> TestResult {
    let links = allblue_net::interfaces()?;
    let iface = links
        .iter()
        .find(|link| link.binding.local_ip == local().local_ip)
        .ok_or("missing loopback")?;
    assert_eq!(iface.kind, allblue_net::InterfaceKind::Loopback);
    assert!(iface.binding.interface_index.is_some() && iface.prefix_len <= 32);
    let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let cfg = NetDiscoveryConfig {
        bind: Some(iface.binding.clone()),
        udp_probes: vec![probe(
            peer.local_addr()?.port(),
            150,
            UdpProbeTarget::Unicast("127.0.0.1".into()),
        )],
        ..Default::default()
    };
    let (tx, _) = mpsc::channel();
    let session = NetDiscoveryProvider::start(cfg, Arc::new(Sink(tx)))?;
    session.stop();
    peer.set_read_timeout(Some(Duration::from_millis(220)))?;
    assert!(peer.recv_from(&mut [0; 1]).is_err());
    Ok(())
}
