use super::*;

#[test]
fn stops_at_the_first_engine_that_opens() {
    let order = [UsbBackend::UsbPrint, UsbBackend::WinUsb, UsbBackend::Libusb];
    for (i, &winner) in order.iter().enumerate() {
        let mut calls = Vec::new();
        let result = probe(
            &UsbEndpoint::default_for(1, 2),
            true,
            |backend, _| {
                calls.push(backend);
                if backend == winner {
                    Ok(42)
                } else {
                    Err(Error::disconnected())
                }
            },
            || panic!("Probing succeeded"),
        );
        assert_eq!(result.ok(), Some(42));
        assert_eq!(calls, &order[..=i]);
    }
}

#[test]
fn aggregates_only_enabled_engines_and_reports_the_binding() {
    for (enabled, status, expected, hint) in [
        (
            false,
            Binding::Absent,
            ErrorCode::NotFound,
            "check its connection",
        ),
        (
            true,
            Binding::Serial,
            ErrorCode::Unsupported,
            "open via SerialEndpoint instead",
        ),
        (
            true,
            Binding::Present,
            ErrorCode::Permission,
            "check device permissions",
        ),
    ] {
        let err = probe::<()>(
            &UsbEndpoint::default_for(1, 2),
            enabled,
            |backend, _| {
                Err(match backend {
                    UsbBackend::WinUsb if matches!(status, Binding::Present) => {
                        Error::new(ErrorCode::Permission, "access denied")
                    }
                    _ => Error::new(ErrorCode::NotFound, "no match"),
                })
            },
            || Some(status),
        )
        .err();
        let Some(err) = err else {
            panic!("All probes failed")
        };
        assert_eq!(err.code(), expected);
        assert!(err.message().contains(hint));
        assert!(err.message().contains("UsbPrint: no match; WinUSB: "));
        assert_eq!(err.message().contains("; libusb: no match"), enabled);
    }
}

#[test]
fn discovery_merges_physical_ids_but_preserves_interfaces_and_identical_units() {
    use crate::{discovery::device, UsbDetail};
    let unit = |id: &str, interface_number| {
        device(
            id.into(),
            None,
            UsbDetail {
                vid: 1,
                pid: 2,
                serial_number: None,
                interface_number,
                ..Default::default()
            },
        )
    };
    let printers = [
        ("location-a".into(), unit("printer-a-0", Some(0))),
        ("location-a".into(), unit("printer-a-1", Some(1))),
        ("location-a".into(), unit("printer-a-1", Some(1))),
        ("location-b".into(), unit("location-b", None)),
    ];
    let native = ["location-a", "location-b", "location-c"].map(|id| unit(id, None));
    let merged = merge_snapshot(printers, native);
    let ids: Vec<_> = merged.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        ids,
        ["printer-a-0", "printer-a-1", "location-b", "location-c"]
    );
}

#[test]
fn fallback_keeps_the_selected_interface_when_an_identical_peer_remains() -> Result<()> {
    use crate::{discovery::device, UsbDetail, UsbDeviceExt};

    let ids = [
        r"USB\VID_1209&PID_0001&MI_01\7&AAA&0&0001",
        r"USB\VID_1209&PID_0001&MI_01\7&BBB&0&0001",
    ];
    for serial in [None, Some("DUPLICATE")] {
        for selected in ids {
            let device = device(
                selected.into(),
                None,
                UsbDetail {
                    vid: 0x1209,
                    pid: 1,
                    serial_number: serial.map(str::to_owned),
                    interface_number: Some(1),
                    ..Default::default()
                },
            );
            let endpoint = device.to_endpoint()?;
            for engine in [UsbBackend::UsbPrint, UsbBackend::WinUsb] {
                for attached in [true, false] {
                    let result = probe(
                        &endpoint,
                        true,
                        |backend, ep| {
                            assert_eq!(ep.device_id.as_deref(), Some(selected));
                            assert_eq!(ep.interface_number, Some(1));
                            assert!(ep.matches(0x1209, 1, serial));
                            let candidates: &[&str] = if backend == engine {
                                &ids
                            } else if backend == UsbBackend::Libusb {
                                &["usb:1:2", "usb:1:3"]
                            } else {
                                &[]
                            };
                            candidates
                                .iter()
                                .copied()
                                .filter(|id| attached || *id != selected)
                                .find(|id| ep.matches_id(id))
                                .ok_or_else(|| {
                                    Error::new(ErrorCode::NotFound, "No matching interface")
                                })
                        },
                        || Some(Binding::Absent),
                    );
                    if attached {
                        assert_eq!(result.ok(), Some(selected));
                    } else {
                        assert_eq!(result.err().map(|e| e.code()), Some(ErrorCode::NotFound));
                    }
                }
            }
        }
    }
    Ok(())
}
