//! Run an SDK consumer against a private Linux BlueZ instance.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
#[allow(dead_code)]
#[path = "../tests/linux_bluez/fixture.rs"]
mod fixture;

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn main() -> fixture::TestResult {
    use fixture::{Fixture, ADDRESS, SERVICE};
    use std::{env, process::Command};

    let mut args = env::args_os().skip(1);
    let consumer = args
        .next()
        .ok_or("Pass the SDK consumer command and its arguments")?;
    let peer = Fixture::new(false)?;
    peer.state
        .advertise_on_start
        .store(true, std::sync::atomic::Ordering::Release);
    for (suffix, uuid) in [("0001", "ff01"), ("0003", "ff03"), ("0004", "ff04")] {
        peer.add_characteristic(&format!("{SERVICE}/char{suffix}"), uuid)?;
    }
    let packets = tempfile::NamedTempFile::new()?;
    *peer
        .state
        .packet_log
        .lock()
        .map_err(|_| "Packet log unavailable")? = Some(packets.reopen()?);
    let status = Command::new(consumer)
        .args(args)
        .env("DBUS_SYSTEM_BUS_ADDRESS", &peer.address)
        .env("ALLBLUE_FIXTURE_BLE_ID", ADDRESS)
        .env("ALLBLUE_FIXTURE_BLE_PACKETS", packets.path())
        .status()?;
    if !status.success() {
        return Err(format!("BLE consumer failed: {status}").into());
    }
    Ok(())
}

#[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]
fn main() {
    eprintln!("This fixture requires Linux and dbus-daemon");
    std::process::exit(1);
}
