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
    assert_eq!(select_protocol(None, &offered)?, "com.example.first");
    assert_eq!(
        select_protocol(Some("com.example.second"), &offered)?,
        "com.example.second"
    );
    for requested in [Some(""), Some("com.example.Second"), Some("other")] {
        assert!(matches!(select_protocol(requested,&offered),
            Err(e) if e.code() == ErrorCode::NotFound && e.message().contains("UISupportedExternalAccessoryProtocols")));
    }
    assert!(select_protocol(None, &[]).is_err());
    assert!(select_protocol(None, &[String::new()]).is_err());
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
