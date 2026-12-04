use crate::Result;
use allblue_classic::{
    backend::NativeBackend, config::parse_address, devices, discover_with_options,
    ClassicChannelDriver, ClassicDiscoveryOptions, ClassicEndpoint, DeviceFilter,
};
use allblue_core::{DeviceDetail, ErrorCode, WriteMode};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_millis(750);
const PROBE: &[u8] = b"ABH-SPP\x00\xff";

fn validate_id(id: &str) -> Result {
    if !id.starts_with("Bluetooth#") || parse_address(id).is_err() {
        return Err(
            "Supply a historical WinRT DeviceInformation.Id() from the same Windows adapter".into(),
        );
    }
    Ok(())
}

pub fn live(saved_id: &str, pairing: &str) -> Result {
    validate_id(saved_id)?;
    let paired = match pairing {
        "paired" => true,
        "unpaired" => false,
        _ => return Err("Pairing must be paired or unpaired".into()),
    };
    let backend = NativeBackend;
    let filter = paired.then(|| -> DeviceFilter {
        Arc::new(|device| matches!(&device.detail, DeviceDetail::Classic(detail) if detail.paired))
    });
    let start = Instant::now();
    println!(
        "inquiry_start window_ms={} utc_ms={}",
        WINDOW.as_millis(),
        crate::utc_ms()
    );
    let watcher = discover_with_options(
        &backend,
        filter,
        ClassicDiscoveryOptions {
            include_cached: false,
        },
    )?;
    let mut matched = false;
    while start.elapsed() < WINDOW {
        if let Some(device) = watcher.try_next()? {
            let at = start.elapsed();
            println!(
                "sighting t_ms={} utc_ms={} id={:?} detail={:?}",
                at.as_millis(),
                crate::utc_ms(),
                device.id,
                device.detail
            );
            if at < WINDOW && device.id == saved_id {
                matched |= matches!(device.detail, DeviceDetail::Classic(detail) if detail.paired == paired);
            }
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
    watcher.close();
    println!("watcher_closed t_ms={}", start.elapsed().as_millis());
    if !matches!(watcher.try_next(), Err(e) if e.code() == ErrorCode::Disconnected) {
        return Err("Closed watcher did not report disconnection".into());
    }
    if !matched {
        return Err(
            "No matching live sighting with the saved ID and pairing state before 750 ms".into(),
        );
    }
    Ok(())
}

pub fn identity(saved_id: &str, mac: &str) -> Result {
    validate_id(saved_id)?;
    let address = parse_address(mac)?;
    if parse_address(saved_id)? != address || mac.starts_with("Bluetooth#") {
        return Err("The two input spellings must identify the same SPP peer".into());
    }
    let backend = NativeBackend;
    let mut failures = Vec::new();
    for (spelling, id) in [("saved-winrt", saved_id), ("legacy-mac", mac)] {
        let start = Instant::now();
        match echo(&backend, id) {
            Ok(()) => println!(
                "rfcomm_echo spelling={spelling} elapsed_ms={}",
                start.elapsed().as_millis()
            ),
            Err(error) => {
                eprintln!("rfcomm_echo spelling={spelling} error={error}");
                failures.push(spelling);
            }
        }
    }
    let snapshot = devices(&backend, None)?;
    let mut saved_paired = false;
    for device in snapshot
        .iter()
        .filter(|device| parse_address(&device.id).ok() == Some(address))
    {
        if let DeviceDetail::Classic(detail) = &device.detail {
            println!(
                "paired_snapshot id={:?} paired={}",
                device.id, detail.paired
            );
            saved_paired |= device.id == saved_id && detail.paired;
        }
    }
    if !saved_paired {
        failures.push("paired snapshot saved ID");
    }
    if !failures.is_empty() {
        return Err(format!("Classic identity checks failed: {}", failures.join(", ")).into());
    }
    Ok(())
}

fn echo(backend: &NativeBackend, id: &str) -> Result {
    let channel = ClassicChannelDriver::open(backend, ClassicEndpoint::new(id))?;
    channel.write(PROBE, WriteMode::Default)?;
    let mut reply = [0; PROBE.len()];
    channel.read_exact(&mut reply, Duration::from_secs(2))?;
    channel.close()?;
    if reply != PROBE {
        return Err("SPP peer returned a mismatched echo".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_id_validation_requires_winrt_spelling() {
        assert!(validate_id("AA:BB:CC:DD:EE:FF").is_err());
        assert!(validate_id("Bluetooth#invalid").is_err());
        assert!(validate_id("Bluetooth#Bluetooth00:11:22:33:44:55-AA:BB:CC:DD:EE:FF").is_ok());
    }
}
