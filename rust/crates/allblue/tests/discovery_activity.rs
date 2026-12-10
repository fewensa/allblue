#[cfg(all(feature = "serial", all(target_os = "linux", not(target_env = "ohos"))))]
#[test]
fn public_serial_monitor_tracks_only_discovery() -> allblue::Result<()> {
    use allblue::{ALLBlue, Transport};
    let mut observer = ALLBlue::watch_discovery_state(Transport::Serial)?;
    assert_eq!(observer.next(), Some(false));
    ALLBlue::devices(Transport::Serial, None)?;
    assert!(!ALLBlue::is_discovering(Transport::Serial)?);
    let first = ALLBlue::discover(Transport::Serial, None)?;
    let second = ALLBlue::discover(Transport::Serial, None)?;
    assert_eq!(observer.next(), Some(true));
    drop(first);
    assert!(ALLBlue::is_discovering(Transport::All)?);
    assert_eq!(observer.try_next(), None);
    drop(second);
    assert_eq!(observer.next(), Some(false));
    Ok(())
}
#[cfg(not(feature = "ble"))]
#[test]
fn disabled_ble_observation_returns_unsupported() {
    use allblue::{ALLBlue, ErrorCode, Transport};
    assert_eq!(
        ALLBlue::is_discovering(Transport::Ble).unwrap_err().code(),
        ErrorCode::Unsupported
    );
    assert!(
        matches!(ALLBlue::watch_discovery_state(Transport::Ble), Err(e) if e.code() == ErrorCode::Unsupported)
    );
}
