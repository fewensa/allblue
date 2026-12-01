use allblue_core::{Error, ErrorCode, RawDriver, Result, Transport, WriteMode};
use allblue_serial::{
    backend::MockSerialBackend, devices_with_backend, discover_with_backend, SerialChannelDriver,
    SerialDetail, SerialDeviceExt, SerialEndpoint,
};
use std::{sync::Arc, time::Duration};

fn port(path: &str) -> SerialDetail {
    SerialDetail {
        path: path.into(),
        vid: Some(0x1234),
        pid: Some(0x5678),
        serial_number: Some("abc".into()),
    }
}

#[test]
fn snapshot_hotplug_filter_and_endpoint() -> Result<()> {
    let backend = MockSerialBackend::default();
    backend.add_port(port("port1"));
    let list = devices_with_backend(&backend, None)?;
    assert_eq!(list.len(), 1);
    let endpoint = list[0].to_endpoint()?;
    assert_eq!(endpoint.path, "port1");
    assert_eq!((endpoint.vid, endpoint.pid), (Some(0x1234), Some(0x5678)));
    assert_eq!(endpoint.baud_rate, 115200);
    assert_eq!(endpoint.channel.ring_capacity, 64 * 1024);
    let mut wrong = list[0].clone();
    wrong.transport = Transport::Usb;
    assert!(matches!(wrong.to_endpoint(),Err(e) if e.code()==ErrorCode::InvalidArg));
    let watcher = discover_with_backend(&backend, Some(Arc::new(|d| d.id != "hidden")))?;
    assert_eq!(watcher.try_next()?, Some(list[0].clone()));
    backend.add_port(port("hidden"));
    backend.add_port(port("port2"));
    assert_eq!(watcher.try_next()?.map(|d| d.id), Some("port2".into()));
    assert!(watcher.try_next()?.is_none());
    watcher.close();
    Ok(())
}

#[test]
fn loopback_modem_and_injected_link_loss() -> Result<()> {
    let backend = MockSerialBackend::default();
    backend.add_port(port("loop"));
    let ch = SerialChannelDriver::open(&backend, SerialEndpoint::new("loop"))?;
    let driver = ch
        .driver_as::<SerialChannelDriver>()
        .ok_or_else(Error::disconnected)?;
    assert_eq!(driver.transport(), Some(Transport::Serial));
    assert_eq!(ch.max_packet_size(), 4096);
    driver.set_dtr(true)?;
    driver.set_rts(true)?;
    assert!(driver.dsr()? && driver.cts()? && driver.dcd()?);
    assert!(!driver.ri()?);
    driver.set_rts(false)?;
    assert!(!driver.cts()?);
    let watcher = ch.watch();
    let data: Vec<u8> = (0..=255).cycle().take(8192).collect();
    ch.write(&data, WriteMode::Default)?;
    driver.flush()?;
    let mut buf = vec![0; data.len()];
    ch.read_exact(&mut buf, Duration::from_secs(1))?;
    assert_eq!(buf, data);
    assert_eq!(watcher.try_read(&mut buf)?, data.len());
    assert_eq!(buf, data);
    backend.inject_error("loop", Error::new(ErrorCode::Io, "Port unplugged"));
    assert!(
        matches!(ch.read(&mut buf,Some(Duration::from_secs(1))),Err(e) if e.code()==ErrorCode::Disconnected)
    );
    ch.close()?;
    Ok(())
}

#[test]
fn rejects_zero_baud_before_open() {
    let backend = MockSerialBackend::default();
    let mut endpoint = SerialEndpoint::new("absent");
    endpoint.baud_rate = 0;
    assert!(
        matches!(SerialChannelDriver::open(&backend,endpoint),Err(e) if e.code()==ErrorCode::InvalidArg)
    );
}
