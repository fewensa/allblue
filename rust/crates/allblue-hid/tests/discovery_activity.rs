#![cfg(all(target_os = "linux", not(target_env = "ohos")))]
use allblue_hid::{ALLBlueHidDevice as Hid, ALLBlueHidInfo, HidResult};
#[test]
fn shared_hid_monitor_is_current_first_and_last_release_stops() -> HidResult<()> {
    let observer = Hid::watch_discovery_state()?;
    assert_eq!(observer.next_state(false), Some(false));
    Hid::devices(None::<fn(&ALLBlueHidInfo) -> bool>)?;
    assert_eq!(observer.next_state(false), None);
    let first = Hid::discover(None::<fn(&ALLBlueHidInfo) -> bool>)?;
    let second = Hid::discover(Some(|_: &ALLBlueHidInfo| false))?;
    assert_eq!(observer.next_state(false), Some(true));
    let late = Hid::watch_discovery_state()?;
    assert_eq!(late.next_state(false), Some(true));
    drop(first);
    assert!(Hid::is_discovering()?);
    assert_eq!(observer.next_state(false), None);
    drop(second);
    assert_eq!(late.next_state(true), Some(false));
    assert_eq!(observer.next_state(true), Some(false));
    late.stop();
    assert_eq!(late.next_state(true), None);
    Ok(())
}
