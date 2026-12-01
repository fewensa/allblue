use super::*;

#[test]
fn distinguishes_usb_serials_from_location_paths() {
    assert_eq!(
        parse_usb_hardware_id(r"usb\vid_0fE6&pid_811e\SN20260001"),
        Some((0x0fe6, 0x811e, None, Some("SN20260001".into())))
    );
    assert_eq!(
        parse_usb_hardware_id(r"USB\VID_0483&PID_5740&mi_0A\7&123&0&0000"),
        Some((0x0483, 0x5740, Some(10), None))
    );
    for invalid in [
        r"PCI\VID_1234&PID_2345\A",
        r"USB\VID_Z123&PID_1234\A",
        r"USB\VID_12&PID_1234\A",
        r"USB\VID_1234&PID_1234&MI_0\A",
        r"USB\VID_1234\A",
        r"USB\VID_1234&PID_1234\",
        r"USB\VID_1234&PID_1234\A\B",
    ] {
        assert_eq!(parse_usb_hardware_id(invalid), None);
    }
}

#[test]
fn parses_long_and_short_fields_within_the_declared_length() {
    for body in [
        "MFG:Acme;MDL:Desk;SN:A;",
        "MANUFACTURER: Acme;MODEL:Desk;SERN:A;",
        "mfg:Acme;mdl:Desk;SERIALNUMBER:A;CMD:PRINT;",
    ] {
        let mut bytes = ((body.len() + 2) as u16).to_be_bytes().to_vec();
        bytes.extend_from_slice(body.as_bytes());
        bytes.extend_from_slice(b"SN:ignored;");
        let id = parse_ieee1284_device_id(&bytes);
        assert_eq!(id.manufacturer.as_deref(), Some("Acme"));
        assert_eq!(id.model.as_deref(), Some("Desk"));
        assert_eq!(id.serial.as_deref(), Some("A"));
    }
}

#[test]
fn tolerates_short_and_invalid_metadata() {
    for data in [&[][..], &[0], &[0, 0, 1], &[0, 1], b"\0\xffBAD;\xff;SN: ;"] {
        assert_eq!(parse_ieee1284_device_id(data), Ieee1284Id::default());
    }
    assert_eq!(
        parse_ieee1284_device_id(b"\xff\xffMDL:Desk;")
            .model
            .as_deref(),
        Some("Desk")
    );
}

#[test]
fn resolves_only_the_matching_usb_parent_and_keeps_the_interface() {
    let child = r"USB\VID_0483&PID_5740&MI_01\7&123&0&0001";
    let parent = r"usb\vid_0483&pid_5740\CaseSensitiveSerial";
    let Some((id, detail)) = resolve_identity(child, || Some(parent.into())) else {
        panic!("Valid USB child")
    };
    assert_eq!(id, parent.to_ascii_uppercase());
    assert_eq!(detail.serial_number.as_deref(), Some("CaseSensitiveSerial"));
    assert_eq!(detail.interface_number, Some(1));
    for other in [None, Some(r"USB\VID_0483&PID_5741\OTHER".into())] {
        let Some((id, detail)) = resolve_identity(child, || other) else {
            panic!("Valid USB child")
        };
        assert_eq!(id, child);
        assert!(detail.serial_number.is_none());
    }
    let Some((_, detail)) = resolve_identity(parent, || panic!("Single interface")) else {
        panic!("Valid USB device")
    };
    assert_eq!(detail.serial_number.as_deref(), Some("CaseSensitiveSerial"));
}
