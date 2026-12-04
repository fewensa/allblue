#![cfg(feature = "net")]

use allblue::{
    net::{self, NetDiscoveryConfig, UdpProbeSpec, UdpProbeTarget},
    ALLBlue, DeviceDetail, DeviceFilter,
};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

#[test]
fn public_filter_controls_retained_discovery() -> Result<(), Box<dyn std::error::Error>> {
    let host = Ipv4Addr::LOCALHOST;
    let link = net::interfaces()?
        .into_iter()
        .find(|i| i.binding.local_ip == Some(IpAddr::V4(host)))
        .ok_or("missing loopback")?;
    let peer = UdpSocket::bind((host, 0))?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    let probe = UdpProbeSpec {
        target: UdpProbeTarget::HostSweep {
            cidr: "127.0.0.1/32".into(),
            max_hosts: 1,
        },
        port: peer.local_addr()?.port(),
        start_after: Duration::ZERO,
        payload: vec![1],
        interval: Duration::from_millis(100),
        response_port: None,
    };
    let config = NetDiscoveryConfig {
        bind: Some(link.binding),
        udp_probes: vec![probe],
        stop_udp_on_first_match: true,
        ..Default::default()
    };
    let filter = DeviceFilter::new(
        |d| matches!(&d.detail, DeviceDetail::Net(n) if n.raw_probe_response == b"accepted"),
    );
    let scan = ALLBlue::discover(config, Some(filter))?;
    let (_, from) = peer.recv_from(&mut [0; 1])?;
    peer.send_to(b"invalid", from)?;
    peer.send_to(b"accepted", from)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let device = loop {
        if let Some(device) = scan.try_next()? {
            break device;
        }
        if Instant::now() > deadline {
            return Err("result timed out".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(matches!(device.detail, DeviceDetail::Net(n) if n.raw_probe_response == b"accepted"));
    scan.close();
    Ok(())
}
