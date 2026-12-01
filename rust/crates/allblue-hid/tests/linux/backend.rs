use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const VENDOR: &[u8] = &[
    0x06, 0, 0xff, 0x09, 0x85, 0xa1, 1, 0x75, 8, 0x95, 64, 0x81, 2, 0x91, 2, 0xb1, 2, 0xc0,
];

#[test]
fn descriptor_counts_fields_per_report_and_skips_long_items() -> HidResult<()> {
    let unnumbered = Layout::parse(VENDOR)?;
    assert!(!unnumbered.numbered);
    assert_eq!((unnumbered.usage_page, unnumbered.usage), (0xff00, 0x85));
    assert_eq!(unnumbered.max_bytes, [64; 3]);

    let numbered = Layout::parse(&[
        0x05, 1, 0x09, 2, 0xa1, 1, 0xfe, 2, 0x85, 0xc0, 0xc0, 0x85, 1, 0x75, 3, 0x95, 2, 0x81, 2,
        0x81, 1, 0xa4, 0x85, 2, 0x75, 8, 0x95, 9, 0x91, 2, 0x85, 3, 0xb1, 2, 0xb4, 0x81, 2, 0xc0,
    ])?;
    assert!(numbered.numbered);
    assert_eq!(numbered.max_bytes, [3, 9, 9]);
    for invalid in [
        &[0xfe, 5, 0, 0][..],
        &[0x06, 1],
        &[0xb4],
        &[0x85, 0],
        &[0x75, 0xff, 0x97, 255, 255, 255, 255, 0x81, 2],
    ] {
        assert!(Layout::parse(invalid).is_err());
    }
    Ok(())
}

#[test]
fn wire_framing_keeps_a_payload_byte_equal_to_the_selector() -> HidResult<()> {
    for id in [0, 1, 255] {
        let data = [id, 0x85, 0];
        let wire = frame(id != 0, id, &data, 3)?;
        assert_eq!(wire, [id, id, 0x85, 0]);
        let input = if id == 0 { &data[..] } else { wire.as_slice() };
        assert_eq!(split_input(id != 0, input)?, (id, &data[..]));
        assert_eq!(feature_payload(id != 0, 3, input)?, (id, &data[..]));
        assert_eq!(feature_payload(id != 0, 3, &wire)?, (id, &data[..]));
    }
    assert!(frame(true, 0, &[], 1).is_err());
    assert!(frame(false, 0, &[0; 2], 1).is_err());
    assert!(split_input(true, &[]).is_err());
    assert!(written(1, 2).is_err());
    Ok(())
}

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unprivileged_snapshot_and_filtered_hotplug() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Fixture(std::env::temp_dir().join(format!(
        "hid-discovery-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    )));
    let class = dir.0.join("class");
    let dev = dir.0.join("dev");
    fs::create_dir_all(&class)?;
    fs::create_dir(&dev)?;
    let attach = |n: u8, vendor: u16| -> io::Result<()> {
        let name = format!("hidraw{n}");
        let d = class.join(&name).join("device");
        fs::create_dir_all(&d)?;
        fs::write(
            d.join("uevent"),
            format!("HID_ID=0003:{vendor:08X}:000000FF\nHID_NAME=Fixture\nHID_UNIQ=serial\n"),
        )?;
        fs::write(d.join("report_descriptor"), VENDOR)?;
        fs::write(dev.join(name), [])
    };
    attach(0, 0x1209)?;
    let snapshot = snapshot(&class)?;
    assert_eq!(snapshot.len(), 1);
    let first = &snapshot[0];
    assert_eq!(first.bus_type, HidBusType::Usb);
    assert_eq!(first.serial_number.as_deref(), Some("serial"));
    assert_eq!(first.max_input_report_len, 64);
    let watcher = monitor(
        &dev,
        class.clone(),
        Some(|d: &ALLBlueHidInfo| d.vid == 0x1209),
    )?;
    attach(1, 0x1234)?;
    attach(2, 0x1209)?;
    let next = watcher
        .queue
        .take(Some(Duration::from_secs(2)), |_| Ok(()))?
        .1;
    assert_eq!(next.path, "/dev/hidraw2");
    drop(watcher);
    Ok(())
}
