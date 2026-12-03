use super::{apple_ea::select_protocol, macos_iobt::uses_rfcomm};
use allblue_core::{ErrorCode, Result};

#[test]
fn macos_routes_only_endpoints_without_a_protocol_to_rfcomm() {
    assert!(uses_rfcomm(true, None));
    assert!(!uses_rfcomm(true, Some("com.example.serial")));
    assert!(!uses_rfcomm(true, Some("")));
    assert!(!uses_rfcomm(false, None));
    assert!(!uses_rfcomm(false, Some("com.example.serial")));
}

#[test]
fn accessory_protocols_match_exactly_and_skip_empty_advertisements() -> Result<()> {
    let offered = [
        String::new(),
        "com.example.first".into(),
        "com.example.second".into(),
    ];
    assert_eq!(
        select_protocol(None, &offered, &offered)?,
        "com.example.first"
    );
    assert_eq!(
        select_protocol(Some("com.example.second"), &offered, &offered)?,
        "com.example.second"
    );
    for (request, declared, code) in [
        (Some(""), &offered[..], ErrorCode::InvalidArg),
        (Some("other"), &offered[..], ErrorCode::Permission),
        (Some("other"), &["other".into()][..], ErrorCode::NotFound),
        (None, &[][..], ErrorCode::Permission),
    ] {
        let result = super::apple_ea::validate_protocol(request, declared)
            .and_then(|()| select_protocol(request, &offered, declared));
        assert!(matches!(result, Err(e) if e.code() == code));
    }
    assert_eq!(
        select_protocol(None, &offered, &offered[2..])?,
        "com.example.second"
    );
    Ok(())
}

#[test]
fn inquiry_addresses_are_canonical() -> Result<()> {
    use super::macos_iobt::normalized_address;
    assert_eq!(
        normalized_address("aa-bb-cc-dd-ee-ff")?,
        "AA:BB:CC:DD:EE:FF"
    );
    assert_eq!(normalized_address("aAbBcCdDeEfF")?, "AA:BB:CC:DD:EE:FF");
    assert!(normalized_address("AA:BB:CC:DD-EE:FF").is_err());
    Ok(())
}
