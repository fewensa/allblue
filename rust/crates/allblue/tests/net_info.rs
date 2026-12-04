#![cfg(feature = "net")]

use allblue::{
    net::{NetworkBinding, TcpEndpoint, UdpEndpoint},
    ALLBlue,
};
use std::net::{IpAddr, TcpListener};

fn check_address(ip: IpAddr) {
    let listener = TcpListener::bind((ip, 0)).unwrap();
    let mut ep = TcpEndpoint::new(ip.to_string(), listener.local_addr().unwrap().port());
    ep.bind = Some(NetworkBinding {
        local_ip: Some(ip),
        ..Default::default()
    });
    let ch = ALLBlue::open(ep).unwrap();
    let (peer, source) = listener.accept().unwrap();
    let snapshot = ch.net_info().unwrap().unwrap();
    assert_eq!(snapshot.local, Some(source));
    assert_eq!(snapshot.remote, Some(peer.local_addr().unwrap()));
    assert_ne!(source.port(), 0);
    ch.close().unwrap();
    assert_eq!(ch.net_info().unwrap(), Some(snapshot));
    #[cfg(feature = "async")]
    assert_eq!(ch.into_async().net_info().unwrap(), Some(snapshot));
}

#[test]
fn connected_addresses_match_peer() {
    check_address("127.0.0.1".parse().unwrap());
    if TcpListener::bind("[::1]:0").is_ok() {
        check_address("::1".parse().unwrap());
    }
}

#[test]
fn datagrams_have_no_tcp_snapshot() {
    let channel = ALLBlue::open(UdpEndpoint::listen(0)).unwrap();
    assert_eq!(channel.net_info().unwrap(), None);
}
