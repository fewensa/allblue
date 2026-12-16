#![cfg(target_os = "linux")]
use allblue_core::{DisconnectKind, OpenControl, WriteMode};
use allblue_net::{
    association_ready, SsidMatch, TcpChannelDriver, TcpEndpoint, UdpChannelDriver, UdpEndpoint,
    WifiHotspotConfig,
};
use std::fs;
use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn shared_hotspot_routes_tcp_udp_and_reports_loss() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(dir) = std::env::var_os("ALLBLUE_HOTSPOT_FIXTURE") {
        // Emulate a host runtime that consumes ordinary subprocess exit statuses.
        // SAFETY: SIG_IGN is valid for SIGCHLD. Only this fixture process changes it.
        let previous = unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
        assert_ne!(previous, libc::SIG_ERR);
        return exercise(Path::new(&dir));
    }
    let dir = std::env::temp_dir().join(format!("allblue-hotspot-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let executable = dir.join("nmcli");
    fs::write(&executable, include_bytes!("fixtures/nmcli.sh"))?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "shared_hotspot_routes_tcp_udp_and_reports_loss"])
        .env("ALLBLUE_HOTSPOT_FIXTURE", &dir)
        .env(
            "PATH",
            std::env::join_paths([dir.as_path(), Path::new("/usr/bin"), Path::new("/bin")])?,
        )
        .status()?;
    fs::remove_dir_all(dir)?;
    assert!(status.success());
    Ok(())
}

fn exercise(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let wifi = WifiHotspotConfig::new(SsidMatch::Exact("Printer".into()));
    let control = OpenControl::new(None)?;
    let tcp_peer = TcpListener::bind("127.0.0.1:0")?;
    let udp_peer = UdpSocket::bind("127.0.0.1:0")?;
    udp_peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut tcp = TcpEndpoint::new("127.0.0.1", tcp_peer.local_addr()?.port());
    tcp.wifi = Some(wifi.clone());
    let mut udp = UdpEndpoint::new("127.0.0.1", udp_peer.local_addr()?.port());
    udp.wifi = Some(wifi.clone());

    assert!(!association_ready(&wifi)?);
    let stream =
        TcpChannelDriver::open_with_control(tcp.clone(), Default::default(), true, &control)?;
    let (mut peer, _) = tcp_peer.accept()?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    assert!(association_ready(&wifi)?);
    let datagrams = UdpChannelDriver::open(udp.clone(), Default::default())?;
    let mut invalid = udp.clone();
    invalid.max_datagram_size = u16::MAX;
    assert!(UdpChannelDriver::open(invalid, Default::default()).is_err());
    stream.write(b"T", WriteMode::Default)?;
    let mut byte = [0];
    peer.read_exact(&mut byte)?;
    assert_eq!(&byte, b"T");
    stream.close()?;
    datagrams.write(b"U", WriteMode::Default)?;
    assert_eq!(udp_peer.recv_from(&mut byte)?.0, 1);
    assert_eq!(&byte, b"U");
    assert_eq!(fs::read_to_string(dir.join("calls"))?, "add\nup\n");
    datagrams.close()?;
    assert_eq!(fs::read_to_string(dir.join("calls"))?, "add\nup\ndelete\n");

    fs::write(dir.join("current"), "Printer\n")?;
    let stream = TcpChannelDriver::open(tcp, Default::default())?;
    let (_peer, _) = tcp_peer.accept()?;
    let datagrams = UdpChannelDriver::open(udp, Default::default())?;
    fs::write(dir.join("current"), "Office\n")?;
    let start = Instant::now();
    for channel in [stream, datagrams] {
        while channel.disconnect_reason().is_none() {
            assert!(start.elapsed() < Duration::from_secs(4));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            channel.disconnect_reason().unwrap().kind,
            DisconnectKind::NetworkLost
        );
        channel.close()?;
    }
    assert_eq!(fs::read_to_string(dir.join("current"))?, "Office\n");
    assert_eq!(fs::read_to_string(dir.join("calls"))?, "add\nup\ndelete\n");

    fs::remove_file(dir.join("current"))?;
    fs::write(dir.join("timeout-add"), "")?;
    let error = allblue_net::WifiHotspot::connect(wifi).err().unwrap();
    assert_eq!(error.code(), allblue_core::ErrorCode::Timeout);
    assert_eq!(
        fs::read_to_string(dir.join("calls"))?,
        "add\nup\ndelete\nadd\ndelete\n"
    );
    Ok(())
}
