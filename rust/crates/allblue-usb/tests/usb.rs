use allblue_core::{ConnectionState, DeviceDetail, ErrorCode, Result, Transport, WriteMode};
use allblue_usb::{
    backend::{select_endpoints, BulkEndpoints, MockUsbBackend, UsbInterface},
    devices, discover, DeviceFilter, UsbBackend, UsbChannelDriver, UsbDetail, UsbDeviceExt,
    UsbEndpoint,
};
use std::{
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

fn interface(number: u8, class: u8, endpoints: &[u8]) -> UsbInterface {
    UsbInterface {
        number,
        alternate: 0,
        class,
        bulk_endpoints: endpoints.to_vec(),
    }
}

fn endpoint() -> UsbEndpoint {
    UsbEndpoint::default_for(0x1209, 1)
}

fn plug(bus: &MockUsbBackend, serial: &str) -> Result<()> {
    let detail = UsbDetail {
        vid: 0x1209,
        pid: 1,
        serial_number: Some(serial.into()),
        interface_number: None,
        ..Default::default()
    };
    bus.plug(serial, detail, vec![interface(1, 7, &[2, 0x82])])
}

#[test]
fn selects_a_matching_pair_from_one_alternate_setting() -> Result<()> {
    let alts = vec![
        interface(0, 3, &[1, 0x81]),
        interface(2, 0xff, &[3, 0x83]),
        interface(1, 7, &[2, 0x82]),
        interface(3, 8, &[4]),
        UsbInterface {
            alternate: 1,
            ..interface(1, 7, &[5])
        },
    ];
    let mut ep = endpoint();
    assert_eq!(
        select_endpoints(&ep, alts.clone())?,
        BulkEndpoints {
            interface: 1,
            alternate: 0,
            output: 2,
            input: Some(0x82)
        }
    );
    ep.out_endpoint = Some(5);
    assert_eq!(select_endpoints(&ep, alts.clone())?.input, None);
    ep.in_endpoint = Some(0x82);
    assert_eq!(
        select_endpoints(&ep, alts.clone()).err().map(|e| e.code()),
        Some(ErrorCode::NotFound)
    );
    ep.out_endpoint = Some(0x82);
    assert_eq!(
        select_endpoints(&ep, alts.clone()).err().map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    ep = endpoint();
    ep.in_endpoint = Some(1);
    assert_eq!(
        select_endpoints(&ep, alts.clone()).err().map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    ep = endpoint();
    ep.interface_number = Some(2);
    assert_eq!(select_endpoints(&ep, alts)?.output, 3);
    assert_eq!(
        select_endpoints(&endpoint(), [interface(0, 8, &[1])])
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::NotFound)
    );
    Ok(())
}

#[test]
fn push_first_input_and_loopback_use_independent_read_tracks() -> Result<()> {
    let bus = MockUsbBackend::default();
    plug(&bus, "A")?;
    let ch = UsbChannelDriver::open(&bus, endpoint())?;
    let mut watch = ch.watch();
    bus.push("A", b"status")?;
    ch.clear_read_buffer();
    ch.write(b"reply", WriteMode::Default)?;
    let mut data = [0; 5];
    ch.read_exact(&mut data, Duration::from_secs(1))?;
    assert_eq!(&data, b"reply");
    assert_eq!(watch.next().as_deref(), Some(b"status".as_slice()));
    assert_eq!(watch.next().as_deref(), Some(b"reply".as_slice()));
    bus.push("A", b"again")?;
    assert_eq!(watch.next().as_deref(), Some(b"again".as_slice()));
    ch.read_exact(&mut data, Duration::from_secs(1))?;
    assert_eq!(&data, b"again");
    Ok(())
}

#[test]
fn discovers_serials_and_routes_identical_models_independently() -> Result<()> {
    let bus = MockUsbBackend::default();
    plug(&bus, "A")?;
    let mut watcher = discover(&bus, None)?;
    assert_eq!(watcher.try_next()?.map(|d| d.id).as_deref(), Some("A"));
    let b_only: DeviceFilter = Arc::new(|d| d.id == "B");
    let filtered = discover(&bus, Some(b_only.clone()))?;
    assert!(filtered.try_next()?.is_none());
    plug(&bus, "B")?;
    let device = filtered
        .try_next()?
        .ok_or_else(allblue_core::Error::disconnected)?;
    assert_eq!(
        devices(&bus, Some(b_only))?.as_slice(),
        std::slice::from_ref(&device)
    );
    assert_eq!(device.transport, Transport::Usb);
    assert!(matches!(device.detail, DeviceDetail::Usb(_)));
    assert_eq!(watcher.next(), Some(device.clone()));
    let mut a = endpoint();
    a.serial_number = Some("A".into());
    let first = UsbChannelDriver::open(&bus, a)?;
    let second = UsbChannelDriver::open(&bus, device.to_endpoint()?)?;
    bus.push("B", b"B")?;
    let mut byte = [0];
    assert_eq!(first.try_read(&mut byte)?, 0);
    second.read_exact(&mut byte, Duration::from_secs(1))?;
    assert_eq!(byte, *b"B");
    let (terminal, events) = mpsc::channel();
    second.watch_state_with_callback(Box::new(move |state| {
        if state == ConnectionState::Disconnected {
            let _ = terminal.send(());
        }
    }))?;
    bus.unplug("B")?;
    second.close()?;
    events
        .recv_timeout(Duration::from_secs(1))
        .map_err(|_| allblue_core::Error::timeout())?;
    assert!(events.try_recv().is_err());
    assert_eq!(second.state(), ConnectionState::Disconnected);
    assert_eq!(
        second.disconnect_reason().map(|r| r.kind),
        Some(allblue_core::DisconnectKind::DeviceRemoved)
    );
    assert_eq!(first.state(), ConnectionState::Connected);
    assert!(
        matches!(UsbChannelDriver::open(&bus, device.to_endpoint()?), Err(e) if e.code() == ErrorCode::NotFound)
    );
    Ok(())
}

#[test]
fn unplug_and_close_wake_blocked_reads_and_watchers() -> Result<()> {
    for unplug in [true, false] {
        let bus = MockUsbBackend::default();
        plug(&bus, "A")?;
        let ch = UsbChannelDriver::open(&bus, endpoint())?;
        let reader = ch.clone();
        let mut watcher = ch.watch();
        let (ready, waiting) = mpsc::channel();
        let (done, completed) = mpsc::channel();
        thread::scope(|scope| {
            let ready_read = ready.clone();
            let done_read = done.clone();
            scope.spawn(move || {
                assert!(ready_read.send(()).is_ok());
                let result = reader.read_exact(&mut [0], Duration::from_secs(2));
                assert!(done_read
                    .send(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected))
                    .is_ok());
            });
            scope.spawn(move || {
                assert!(ready.send(()).is_ok());
                assert!(done.send(watcher.next().is_none()).is_ok());
            });
            for _ in 0..2 {
                assert!(waiting.recv_timeout(Duration::from_secs(1)).is_ok());
            }
            assert!(matches!(
                completed.recv_timeout(Duration::from_millis(5)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            let start = Instant::now();
            if unplug {
                bus.unplug("A")?;
            } else {
                ch.close()?;
            }
            for _ in 0..2 {
                let left = Duration::from_millis(20).saturating_sub(start.elapsed());
                assert_eq!(completed.recv_timeout(left), Ok(true));
            }
            assert!(start.elapsed() < Duration::from_millis(20));
            ch.close()
        })?;
    }
    Ok(())
}

#[test]
fn backend_values_match_the_public_contract() {
    assert_eq!(
        [
            UsbBackend::Auto as i32,
            UsbBackend::UsbPrint as i32,
            UsbBackend::WinUsb as i32,
            UsbBackend::Libusb as i32
        ],
        [0, 1, 2, 3]
    );
}

#[cfg(not(feature = "libusb"))]
#[test]
fn disabled_libusb_returns_unsupported() {
    use allblue_usb::{backend::LibusbBackend, open_usb, UsbTransportBackend};
    assert!(matches!(LibusbBackend.devices(), Err(e) if e.code() == ErrorCode::Unsupported));
    let ep = UsbEndpoint {
        backend: UsbBackend::Libusb,
        ..endpoint()
    };
    assert!(matches!(open_usb(ep), Err(e) if e.code() == ErrorCode::Unsupported));
}

#[test]
fn exact_identity_configuration_alternate_and_driver_policy() -> Result<()> {
    let bus = MockUsbBackend::default();
    let detail = UsbDetail {
        vid: 0x1209,
        pid: 1,
        serial_number: None,
        interface_number: None,
        ..Default::default()
    };
    let iface = UsbInterface {
        alternate: 2,
        ..interface(1, 7, &[1, 0x81])
    };
    bus.plug_configuration("one", detail.clone(), 3, vec![iface.clone()], false)?;
    bus.plug_configuration("two", detail, 3, vec![iface], true)?;
    let mut ep = endpoint()
        .with_device_id("two".into())
        .with_configuration_value(3)
        .with_alternate_setting(2)
        .with_detach_kernel_driver(false);
    assert_eq!(
        UsbChannelDriver::open(&bus, ep.clone())
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::Busy)
    );
    ep.detach_kernel_driver = None;
    let ch = UsbChannelDriver::open(&bus, ep.clone())?;
    bus.push("one", b"A")?;
    bus.push("two", b"B")?;
    let mut byte = [0];
    assert_eq!(ch.try_read(&mut byte)?, 1);
    assert_eq!(byte, [b'B']);
    for bad in [
        ep.clone().with_configuration_value(4),
        ep.with_alternate_setting(0),
    ] {
        assert_eq!(
            UsbChannelDriver::open(&bus, bad).err().map(|e| e.code()),
            Some(ErrorCode::NotFound)
        );
    }
    Ok(())
}
