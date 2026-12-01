use super::{available, TestResult, LIMIT};
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo};
use allblue_hwsim::{
    bus::linux_uhid::{HidPeripheral, UhidVirtualDevice},
    twins::*,
};
use std::fs::OpenOptions;

#[test]
fn uhid_hotplug_output_feature_and_input_tee() -> TestResult {
    if !available(
        "UHID",
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/uhid")
            .map(drop),
    )? {
        return Ok(());
    }
    for numbered in [false, true] {
        let serial = format!("SIM-HID-{}-{numbered}", std::process::id());
        let target = serial.clone();
        let mut discovery = ALLBlueHidDevice::discover(Some(move |info: &ALLBlueHidInfo| {
            info.serial_number.as_ref() == Some(&target)
        }))?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(discovery.next());
        });
        let (twin, input, output, feature, in_len, out_len, feature_len) = if numbered {
            let mut t = HidNumberedTwin::new(&serial);
            t.set_echo_output_to_input(true);
            (HidPeripheral::Numbered(t), 1, 2, 5, 16, 32, 64)
        } else {
            let mut t = HidUnnumbered0x00Twin::new(&serial);
            t.set_echo_output_to_input(true);
            (HidPeripheral::Unnumbered(t), 0, 0, 0, 64, 64, 32)
        };
        let wire = UhidVirtualDevice::open(twin)?;
        wire.wait_hidraw(LIMIT)?;
        let info = rx.recv_timeout(LIMIT)?.ok_or("HID discovery ended")?;
        assert_eq!(
            ALLBlueHidDevice::devices(Some(
                |d: &ALLBlueHidInfo| d.serial_number.as_ref() == Some(&serial)
            ))?
            .len(),
            1
        );
        let dev = ALLBlueHidDevice::open(&info)?;
        let mut watch = dev.watch_input_reports();
        let mut buf = [0; 64];
        for byte in [0x00, 0x71] {
            if byte == 0 {
                wire.push_input_report(input, &vec![byte; in_len])?;
            } else {
                assert_eq!(
                    dev.write_output_report(output, &vec![byte; out_len])?,
                    out_len
                );
            }
            assert_eq!(
                dev.read_input_report(&mut buf, Some(LIMIT))?,
                (input, in_len)
            );
            assert_eq!(&buf[..in_len], vec![byte; in_len]);
            let frame = watch.next().ok_or("input watcher ended")?;
            assert_eq!(frame.report_id, input);
            assert_eq!(frame.payload.as_ref(), &buf[..in_len]);
        }
        let payload = vec![0x52; feature_len];
        dev.send_feature_report(feature, &payload)?;
        assert_eq!(dev.get_feature_report(feature, &mut buf)?, feature_len);
        assert_eq!(&buf[..feature_len], payload);
        dev.close()?;
    }
    Ok(())
}
