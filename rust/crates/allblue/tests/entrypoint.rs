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

#[cfg(all(feature = "serial", all(target_os = "linux", not(target_env = "ohos"))))]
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
    all(target_os = "linux", not(target_env = "ohos")),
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

#[cfg(all(
    feature = "serial",
    any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android"
    )
))]
#[test]
fn standalone_usb_serial_device_converts_to_host_endpoint() -> allblue::Result<()> {
    use allblue::{ALLBlueDevice, ALLBlueDeviceExt, DeviceDetail, Endpoint, SerialDetail};

    let path = "usb-serial:printer/1/0";
    let device = ALLBlueDevice {
        id: path.into(),
        name: None,
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(SerialDetail {
            path: path.into(),
            vid: Some(0x0403),
            pid: Some(0x6001),
            serial_number: None,
        }),
    };
    #[cfg(target_os = "android")]
    assert!(!allblue::supports_transport(Transport::Serial));
    let Endpoint::Serial(endpoint) = device.to_endpoint()? else {
        return Err(allblue::Error::new(
            ErrorCode::Internal,
            "Expected serial endpoint",
        ));
    };
    assert_eq!(endpoint.path, path);
    assert_eq!(endpoint.vid, Some(0x0403));
    assert_eq!(endpoint.pid, Some(0x6001));
    Ok(())
}
