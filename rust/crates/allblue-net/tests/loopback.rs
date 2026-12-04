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
    assert_eq!(
        channel.disconnect_reason().map(|r| r.kind),
        Some(allblue_core::DisconnectKind::PeerClosed)
    );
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
        let packet = got.ok_or("missing datagram")?;
        assert_eq!(packet.remote_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(packet.remote_port, Some(peer.local_addr()?.port()));
        assert_eq!(packet.source_address, Some(peer.local_addr()?.to_string()));
        assert_eq!(packet.data, data);
    }
    Ok(())
}

#[test]
fn delayed_reader_preserves_open_and_half_closed_bursts() -> Result<(), Box<dyn std::error::Error>>
{
    let bytes: Vec<_> = (0..1_048_576u32)
        .map(|i| (i ^ (i >> 8) ^ (i >> 16)) as u8)
        .collect();
    for half_close in [false, true] {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let ch = TcpChannelDriver::open(
            TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port()),
            Default::default(),
        )?;
        let (mut peer, _) = listener.accept()?;
        let (tx, rx) = mpsc::channel();
        let data = bytes.clone();
        let writer = std::thread::spawn(move || -> std::io::Result<()> {
            peer.set_write_timeout(Some(LIMIT))?;
            peer.write_all(&data)?;
            if half_close {
                peer.shutdown(std::net::Shutdown::Write)?;
            }
            let _ = rx.recv_timeout(LIMIT);
            Ok(())
        });
        std::thread::sleep(Duration::from_millis(500));
        let mut received = vec![0; bytes.len()];
        let mut n = 0;
        let start = Instant::now();
        while n < received.len() {
            n += if half_close {
                ch.try_read(&mut received[n..])?
            } else {
                ch.read(&mut received[n..], Some(LIMIT))?
            };
            assert!(start.elapsed() < LIMIT);
            std::thread::yield_now();
        }
        assert!(received == bytes);
        assert_eq!(ch.dropped_inbound_bytes(), 0);
        tx.send(())?;
        writer.join().map_err(|_| "peer panicked")??;
    }
    Ok(())
}

#[test]
fn reset_preserves_socket_error_and_fin_closes_cleanly() -> Result<(), Box<dyn std::error::Error>> {
    for reset in [false, true] {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let ch = TcpChannelDriver::open(
            TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port()),
            Default::default(),
        )?;
        let (peer, _) = listener.accept()?;
        let bytes = ch.watch();
        let packets = ch.watch_packets();
        if reset {
            socket2::SockRef::from(&peer).set_linger(Some(Duration::ZERO))?;
        } else {
            peer.shutdown(std::net::Shutdown::Write)?;
        }
        drop(peer);
        let error = ch
            .read(&mut [0], Some(LIMIT))
            .err()
            .ok_or("expected terminal error")?;
        let code = if reset {
            allblue_core::ErrorCode::Io
        } else {
            allblue_core::ErrorCode::Disconnected
        };
        assert_eq!(error.code(), code);
        assert_eq!(ch.terminal_error().is_some(), reset);
        if reset {
            assert_eq!(
                std::io::Error::from_raw_os_error(error.os_error().ok_or("missing errno")?).kind(),
                std::io::ErrorKind::ConnectionReset
            );
        }
        wait(|| packets.try_next().is_err());
        assert_eq!(
            packets
                .try_next()
                .err()
                .ok_or("expected terminal error")?
                .code(),
            code
        );
        assert_eq!(
            bytes
                .try_read(&mut [0])
                .err()
                .ok_or("expected terminal error")?
                .code(),
            code
        );
    }
    Ok(())
}

#[test]
fn receive_only_udp_retains_each_sender() -> Result<(), Box<dyn std::error::Error>> {
    let local = (Ipv4Addr::LOCALHOST, 0);
    let port = UdpSocket::bind(local)?.local_addr()?.port();
    let ch = UdpChannelDriver::open(UdpEndpoint::listen(port), Default::default())?;
    let packets = ch.watch_packets();
    let peers = [UdpSocket::bind(local)?, UdpSocket::bind(local)?];
    for (peer, data) in peers.iter().zip([&[0][..], &[1, 2]]) {
        peer.send_to(data, (Ipv4Addr::LOCALHOST, port))?;
        let mut packet = None;
        wait(|| {
            packet = packets.try_next().ok().flatten();
            packet.is_some()
        });
        let packet = packet.ok_or("missing sender")?;
        assert_eq!(packet.data, data);
        assert_eq!(packet.remote_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(packet.remote_port, Some(peer.local_addr()?.port()));
    }
    Ok(())
}

#[test]
fn late_subscriber_reads_entire_burst_after_fin() -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let ch = TcpChannelDriver::open(
        TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port()),
        Default::default(),
    )?;
    let (mut peer, _) = listener.accept()?;
    let data: Vec<_> = (0..1_048_576u32).map(|i| (i ^ (i >> 9)) as u8).collect();
    let payload = data.clone();
    let writer = std::thread::spawn(move || peer.write_all(&payload));
    std::thread::sleep(Duration::from_millis(500));
    let watch = ch.watch_bytes_with_options(allblue_core::WatcherOptions::reliable(1));
    let mut got = vec![0; data.len()];
    let mut count = 0;
    let start = Instant::now();
    while count < got.len() {
        count += watch.try_read(&mut got[count..])?;
        assert!(start.elapsed() < LIMIT);
        std::thread::yield_now();
    }
    writer.join().map_err(|_| "peer panicked")??;
    assert!(data == got);
    assert_eq!(ch.dropped_inbound_bytes(), 0);
    Ok(())
}

#[test]
fn udp_report_keeps_oversize_datagrams_unsent_and_emits_one_submission(
) -> Result<(), Box<dyn std::error::Error>> {
    use allblue_core::{WriteConfirmation, WriteOutcome};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    peer.set_read_timeout(Some(LIMIT))?;
    let mut ep = UdpEndpoint::new("127.0.0.1", peer.local_addr()?.port());
    ep.max_datagram_size = 16;
    let channel = UdpChannelDriver::open(ep, Default::default())?;
    let count = AtomicUsize::new(0);
    let observe = || {
        count.fetch_add(1, Ordering::Relaxed);
    };
    let failed = channel.write_report_with(&[1; 17], WriteMode::Default, Some(&observe));
    assert_eq!(failed.outcome, WriteOutcome::Failure);
    assert_eq!(failed.confirmed_bytes, 0);
    assert_eq!(failed.unsubmitted_bytes, 17);
    assert_eq!(count.load(Ordering::Acquire), 0);
    let report = channel.write_report_with(b"OK", WriteMode::Default, Some(&observe));
    assert_eq!(report.outcome, WriteOutcome::Success);
    assert_eq!(report.confirmation, WriteConfirmation::OsAccepted);
    assert!(report.observes_submission);
    assert_eq!(count.load(Ordering::Acquire), 1);
    let mut buf = [0; 32];
    let (n, _) = peer.recv_from(&mut buf)?;
    assert_eq!(&buf[..n], b"OK");
    channel.close()?;
    Ok(())
}

#[test]
fn cancel_blocked_tcp_write_preserves_the_kernel_accepted_prefix(
) -> Result<(), Box<dyn std::error::Error>> {
    use allblue_core::WriteOutcome;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut ep = TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port());
    ep.send_buffer_size = Some(4096);
    let channel = TcpChannelDriver::open(ep, ChannelConfig::default())?;
    let (mut peer, _) = listener.accept()?;
    peer.set_read_timeout(Some(LIMIT))?;
    let driver = channel
        .driver_as::<TcpChannelDriver>()
        .ok_or("missing TCP driver")?;
    let (finished, result) = mpsc::channel();
    let writer = channel.clone();
    const LEN: usize = 4 * 1024 * 1024;
    let task = std::thread::spawn(move || {
        let report = writer.write_report_with(
            &vec![42; LEN],
            WriteMode::Default,
            Some(&|| panic!("whole write was not submitted")),
        );
        let _ = finished.send(report);
    });
    wait(|| !driver.is_write_ready());
    channel.cancel_writes();
    let report = result.recv_timeout(LIMIT)?;
    task.join().map_err(|_| "write thread panicked")?;
    assert_eq!(report.outcome, WriteOutcome::Cancelled);
    assert!((1..LEN).contains(&report.confirmed_bytes));
    assert_eq!(report.submitted_unknown_bytes, Some(0));
    assert_eq!(report.unsubmitted_bytes, LEN - report.confirmed_bytes);
    let mut prefix = vec![0; report.confirmed_bytes];
    peer.read_exact(&mut prefix)?;
    assert!(prefix.iter().all(|&b| b == 42));
    channel.write(b"X", WriteMode::Default)?;
    let mut marker = [0];
    peer.read_exact(&mut marker)?;
    assert_eq!(&marker, b"X");
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn closing_one_multicast_listener_preserves_the_other() -> Result<(), Box<dyn std::error::Error>> {
    let group = Ipv4Addr::new(239, 255, 42, 1);
    let listener = || -> Result<_, Box<dyn std::error::Error>> {
        let local = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let port = local.local_addr()?.port();
        drop(local);
        let mut endpoint = UdpEndpoint::listen(port);
        endpoint.multicast_group = Some(group.to_string());
        let channel = UdpChannelDriver::open(endpoint, Default::default())?;
        Ok((channel, port))
    };
    let (first, _) = listener()?;
    let (second, port) = listener()?;
    let packets = second.watch_packets();
    first.close()?;
    let sender = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    sender.set_multicast_loop_v4(true)?;
    sender.set_multicast_ttl_v4(0)?; // Local multicast loop only.
    sender.send_to(b"alive", (group, port))?;
    let mut observed = None;
    wait(|| {
        observed = packets.try_next().ok().flatten();
        observed.is_some()
    });
    assert_eq!(observed.ok_or("no local multicast packet")?.data, b"alive");
    second.close()?;
    Ok(())
}
