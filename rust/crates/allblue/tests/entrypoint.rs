use allblue::{ALLBlue, AllBlue, DeviceFilter, ErrorCode, Transport};

#[test]
fn disabled_transports_return_unsupported() {
    for (kind, enabled) in [
        (Transport::Ble, cfg!(feature = "ble")),
        (Transport::Classic, cfg!(feature = "classic")),
        (Transport::Usb, cfg!(feature = "usb")),
        (Transport::Serial, cfg!(feature = "serial")),
    ] {
        if !enabled {
            assert!(
                matches!(AllBlue::devices(kind, None), Err(e) if e.code() == ErrorCode::Unsupported)
            );
            assert!(
                matches!(ALLBlue::discover(kind, Some(DeviceFilter::new(|_| true))), Err(e) if e.code() == ErrorCode::Unsupported)
            );
        }
    }
}

#[test]
fn endpoint_conversions() {
    #[cfg(feature = "ble")]
    assert!(matches!(
        allblue::ble::BleEndpoint::new("ble").into(),
        allblue::Endpoint::Ble(_)
    ));
    #[cfg(feature = "classic")]
    assert!(matches!(
        allblue::classic::ClassicEndpoint::new("classic").into(),
        allblue::Endpoint::Classic(_)
    ));
    #[cfg(feature = "usb")]
    assert!(matches!(
        allblue::usb::UsbEndpoint::default_for(1, 2).into(),
        allblue::Endpoint::Usb(_)
    ));
    #[cfg(feature = "serial")]
    assert!(
        matches!(allblue::serial::SerialEndpoint::new("port", 9600).into(), allblue::Endpoint::Serial(ep) if ep.baud_rate == 9600)
    );
}

#[cfg(not(any(
    feature = "ble",
    feature = "classic",
    feature = "usb",
    feature = "serial",
    feature = "net"
)))]
#[test]
fn an_empty_build_rejects_all_discovery() {
    assert!(
        matches!(AllBlue::devices(Transport::All, None), Err(e) if e.code() == ErrorCode::Unsupported)
    );
    assert!(
        matches!(AllBlue::discover(Transport::All, None), Err(e) if e.code() == ErrorCode::Unsupported)
    );
}

#[cfg(all(feature = "serial", target_os = "linux"))]
#[test]
fn native_snapshot_and_monitor_accept_filters() -> allblue::Result<()> {
    assert!(AllBlue::devices(Transport::Serial, Some(&|_| false))?.is_empty());
    let mut watcher = AllBlue::discover(Transport::Serial, Some(DeviceFilter::new(|_| false)))?;
    assert_eq!(watcher.try_next()?, None);
    watcher.stop();
    assert!(watcher.next().is_none());
    Ok(())
}

#[cfg(all(
    target_os = "linux",
    any(
        feature = "ble",
        feature = "classic",
        feature = "usb",
        feature = "serial",
        feature = "net"
    )
))]
#[test]
fn aggregate_snapshot_and_live_discovery_on_linux() -> allblue::Result<()> {
    assert!(ALLBlue::devices(Transport::All, Some(&|_| false))?.is_empty());
    let mut scans = ALLBlue::discover(Transport::All, Some(DeviceFilter::new(|_| false)))?;
    scans.stop();
    assert!(scans.next().is_none());
    Ok(())
}
