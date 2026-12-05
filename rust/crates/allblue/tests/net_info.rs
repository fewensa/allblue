#![cfg(feature = "net")]

use allblue::{
    net::{NetworkBinding, TcpEndpoint, UdpEndpoint},
    ALLBlue,
};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check_address(ip: IpAddr) -> TestResult {
    let listener = TcpListener::bind((ip, 0))?;
    let mut ep = TcpEndpoint::new(ip.to_string(), listener.local_addr()?.port());
    ep.bind = Some(NetworkBinding {
        local_ip: Some(ip),
        ..Default::default()
    });
    let ch = ALLBlue::open(ep)?;
    let (peer, source) = listener.accept()?;
    let snapshot = ch.net_info()?.ok_or("missing connected TCP snapshot")?;
    assert_eq!(snapshot.local, Some(source));
    assert_eq!(snapshot.remote, Some(peer.local_addr()?));
    assert_ne!(source.port(), 0);
    ch.close()?;
    assert_eq!(ch.net_info()?, Some(snapshot));
    #[cfg(feature = "async")]
    assert_eq!(ch.into_async().net_info()?, Some(snapshot));
    Ok(())
}

#[test]
fn connected_addresses_match_peer() -> TestResult {
    check_address(Ipv4Addr::LOCALHOST.into())?;
    if TcpListener::bind("[::1]:0").is_ok() {
        check_address(Ipv6Addr::LOCALHOST.into())?;
    }
    Ok(())
}

#[test]
fn datagrams_have_no_tcp_snapshot() -> TestResult {
    let channel = ALLBlue::open(UdpEndpoint::listen(0))?;
    assert_eq!(channel.net_info()?, None);
    Ok(())
}
