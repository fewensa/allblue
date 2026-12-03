use allblue_core::{ConnectionState, ErrorCode};
use allblue_net::{TcpChannelDriver, TcpEndpoint};
use std::{
    io::Write,
    net::{Ipv4Addr, TcpListener},
    thread,
    time::Duration,
};

#[test]
fn paused_stream_reset_and_reconnect() -> Result<(), Box<dyn std::error::Error>> {
    let timeout = Duration::from_secs(2);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let payload: Vec<u8> = (0..3_145_728u32).map(|i| (i ^ (i >> 11)) as u8).collect();
    #[cfg(target_os = "linux")]
    let resources = || -> std::io::Result<(usize, usize)> {
        Ok((
            std::fs::read_dir("/proc/self/fd")?.count(),
            std::fs::read_dir("/proc/self/task")?.count(),
        ))
    };
    #[cfg(target_os = "linux")]
    let baseline = resources()?;
    for reset in [true, false, false] {
        let channel = TcpChannelDriver::open(
            TcpEndpoint::new("127.0.0.1", listener.local_addr()?.port()),
            Default::default(),
        )?;
        let (mut peer, _) = listener.accept()?;
        peer.set_write_timeout(Some(timeout))?;
        let (ack, drained) = std::sync::mpsc::channel();
        thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
            let source = &payload;
            let writer = scope.spawn(
                move || -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                    peer.write_all(source)?;
                    drained.recv_timeout(timeout)?;
                    if reset {
                        socket2::SockRef::from(&peer).set_linger(Some(Duration::ZERO))?;
                    }
                    Ok(())
                },
            );
            let mut buf = [0; 16384];
            for (i, chunk) in payload.chunks(buf.len()).enumerate() {
                if i % 32 == 0 {
                    thread::sleep(Duration::from_millis(2));
                }
                channel.read_exact(&mut buf[..chunk.len()], timeout)?;
                assert_eq!(chunk, &buf[..chunk.len()]);
            }
            ack.send(())?;
            writer
                .join()
                .map_err(|_| "peer panicked")?
                .map_err(|e| e.to_string())?;
            Ok(())
        })?;
        let err = channel
            .read(&mut [0], Some(timeout))
            .err()
            .ok_or("missing terminal error")?;
        assert_eq!(
            err.code(),
            if reset {
                ErrorCode::Io
            } else {
                ErrorCode::Disconnected
            }
        );
        assert_eq!(channel.state(), ConnectionState::Disconnected);
        channel.close()?;
        drop(channel);
        #[cfg(target_os = "linux")]
        {
            let start = std::time::Instant::now();
            loop {
                let (fds, threads) = resources()?;
                if fds <= baseline.0 && threads <= baseline.1 {
                    break;
                }
                assert!(
                    start.elapsed() < timeout,
                    "Socket or reader thread still live"
                );
                thread::yield_now();
            }
        }
    }
    Ok(())
}

#[test]
fn pre_cancelled_join_and_unsupported_security() {
    use allblue_net::{
        SsidMatch, WifiHotspot, WifiHotspotConfig, WifiJoinCancellation, WifiSecurity,
    };
    let mut config = WifiHotspotConfig::new(SsidMatch::Exact("test".into()));
    let token = WifiJoinCancellation::default();
    token.cancel();
    config.cancellation = Some(token);
    assert!(matches!(WifiHotspot::connect(config), Err(e) if e.code() == ErrorCode::Cancelled));
    let mut config = WifiHotspotConfig::new(SsidMatch::Exact("test".into()));
    config.security = WifiSecurity::Unsupported;
    assert!(matches!(WifiHotspot::connect(config), Err(e) if e.code() == ErrorCode::Unsupported));
}
