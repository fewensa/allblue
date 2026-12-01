use super::*;

#[test]
fn stops_at_the_first_engine_that_opens() {
    let order = [UsbBackend::UsbPrint, UsbBackend::WinUsb, UsbBackend::Libusb];
    for (i, &winner) in order.iter().enumerate() {
        let mut calls = Vec::new();
        let result = probe(
            true,
            |backend| {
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
            enabled,
            |backend| {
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
