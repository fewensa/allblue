use allblue_core::{ChannelConfig, ConnectionState, RawDriver, WriteMode};
use allblue_net::{TcpChannelDriver, TcpEndpoint, UdpChannelDriver, UdpEndpoint};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(5);
fn wait(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < LIMIT,
            "timed out waiting for channel event"
        );
        std::thread::yield_now()
    }
}
#[test]
fn duplex_tcp_watch_read_and_remote_close() -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let channel = TcpChannelDriver::open(
        TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port()),
        Default::default(),
    )?;
    let driver = channel
        .driver_as::<TcpChannelDriver>()
        .ok_or("missing TCP driver")?;
    assert!(driver.nodelay()?);
    let watch = channel.watch();
    let (mut peer, _) = listener.accept()?;
    peer.set_read_timeout(Some(LIMIT))?;
    channel.write(b"abc", WriteMode::Default)?;
    let mut buffer = [0; 3];
    peer.read_exact(&mut buffer)?;
    assert_eq!(&buffer, b"abc");
    peer.write_all(b"xyz")?;
    channel.read_exact(&mut buffer, LIMIT)?;
    assert_eq!(&buffer, b"xyz");
    let mut copied = 0;
    wait(|| {
        copied += watch.try_read(&mut buffer[copied..]).unwrap_or_default();
        copied == 3
    });
    assert_eq!(&buffer, b"xyz");
    drop(peer);
    wait(|| channel.state() == ConnectionState::Disconnected);
    Ok(())
}
#[test]
fn stalled_peer_resumes_kernel_backpressure() -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut ep = TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port());
    ep.send_buffer_size = Some(4096);
    let config = ChannelConfig {
        write_stall_timeout: Some(LIMIT),
        ..Default::default()
    };
    let channel = TcpChannelDriver::open(ep, config)?;
    let (mut peer, _) = listener.accept()?;
    peer.set_read_timeout(Some(LIMIT))?;
    let driver = channel
        .driver_as::<TcpChannelDriver>()
        .ok_or("missing TCP driver")?;
    const LEN: usize = 4 * 1024 * 1024;
    let (tx, rx) = mpsc::channel();
    let writer = channel.clone();
    std::thread::spawn(move || {
        let _ = tx.send(writer.write(&vec![42; LEN], WriteMode::Default));
    });
    wait(|| !driver.is_write_ready());
    assert!(rx.try_recv().is_err());
    let mut buf = vec![0; LEN];
    peer.read_exact(&mut buf)?;
    assert!(buf.iter().all(|b| *b == 42));
    rx.recv_timeout(LIMIT)??;
    Ok(())
}
#[test]
fn udp_preserves_large_small_and_empty_datagrams() -> Result<(), Box<dyn std::error::Error>> {
    let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    peer.set_read_timeout(Some(LIMIT))?;
    let channel = UdpChannelDriver::open(
        UdpEndpoint::new("127.0.0.1", peer.local_addr()?.port()),
        Default::default(),
    )?;
    assert_eq!(channel.max_packet_size(), 1472);
    let packets = channel.watch_packets();
    channel.write(b"ping", WriteMode::SinglePacket)?;
    let mut req = [0; 8];
    let (n, addr) = peer.recv_from(&mut req)?;
    assert_eq!(&req[..n], b"ping");
    let large = vec![7u8; 3000];
    for data in [large.as_slice(), b"x", &[]] {
        peer.send_to(data, addr)?;
        let mut got = None;
        wait(|| {
            got = packets.try_next().ok().flatten();
            got.is_some()
        });
        assert_eq!(got.ok_or("missing datagram")?.data, data);
    }
    Ok(())
}
