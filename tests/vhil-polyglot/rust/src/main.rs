use allblue::{
    serial::SerialEndpoint, ALLBlue, ConnectionState, CustomFlowConfig, DeviceFilter,
    FlowController, FlowDecision, Transport, WriteMode,
};
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo};
use std::{env, sync::Arc, time::Duration};

struct Flow;
impl FlowController for Flow {
    fn parse_flow_packet(&self, _: &[u8]) -> FlowDecision {
        FlowDecision::default()
    }
}

fn bus(kind: &str) -> Result<(), Box<dyn std::error::Error>> {
    use allblue::{ble::BleEndpoint, classic::ClassicEndpoint, usb::UsbEndpoint, Endpoint};
    if kind == "hid" {
        let vid: u16 = env::var("VHIL_HID_VID")?.parse()?;
        let pid: u16 = env::var("VHIL_HID_PID")?.parse()?;
        let devices =
            ALLBlueHidDevice::devices(Some(|d: &ALLBlueHidInfo| (d.vid, d.pid) == (vid, pid)))?;
        let [info] = devices.as_slice() else {
            return Err("expected one HID twin".into());
        };
        let dev = ALLBlueHidDevice::open(info)?;
        let frame = [0x53; 64];
        assert_eq!(dev.write_output_report(0, &frame)?, 64);
        let mut reply = [0; 64];
        assert_eq!(
            dev.read_input_report(&mut reply, Some(Duration::from_secs(5)))?,
            (0, 64)
        );
        assert_eq!(reply, frame);
        dev.close()?;
        return Ok(());
    }
    let ep: Endpoint = match kind {
        "ble" => BleEndpoint::new(env::var("VHIL_BLE_ADDR")?).into(),
        "spp" => {
            let mut ep = ClassicEndpoint::new(env::var("VHIL_SPP_ADDR")?);
            ep.secure = false;
            ep.rfcomm_channel = env::var("VHIL_RFCOMM_CHANNEL")
                .ok()
                .map(|n| n.parse())
                .transpose()?;
            ep.into()
        }
        "usb" => UsbEndpoint::default_for(
            env::var("VHIL_USB_VID")?.parse()?,
            env::var("VHIL_USB_PID")?.parse()?,
        )
        .into(),
        _ => return Err("unknown transport".into()),
    };
    let ch = ALLBlue::open(ep)?;
    let frame = [0, 83, 255];
    let mode = if kind == "ble" {
        WriteMode::IvtFf03
    } else {
        WriteMode::Default
    };
    ch.write(&frame, mode)?;
    let mut reply = [0; 3];
    ch.read_exact(&mut reply, Duration::from_secs(5))?;
    assert_eq!(reply, frame);
    ch.close()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let kind = env::var("VHIL_CASE")?;
    if kind != "serial" {
        return bus(&kind);
    }
    let limit = Duration::from_secs(5);
    assert!(ALLBlue::devices(
        Transport::Serial,
        Some(&|d| {
            use allblue::ALLBlueDeviceExt;
            assert!(matches!(d.to_endpoint(), Ok(allblue::Endpoint::Serial(_))));
            false
        })
    )?
    .is_empty());
    let scan = ALLBlue::discover(Transport::Serial, Some(DeviceFilter::new(|_| false)))?;
    assert!(scan.try_next()?.is_none());
    scan.stop();
    assert!(ALLBlueHidDevice::devices(Some(|_: &ALLBlueHidInfo| false))?.is_empty());
    let ch = ALLBlue::open(SerialEndpoint::new(env::var("VHIL_PTY_PATH")?, 115200))?;
    assert_eq!(ch.state(), ConnectionState::Connected);
    assert!(ch.max_packet_size() > 0);
    let mut watched = ch.watch();
    let _states = ch.watch_state();
    ch.write(&[0xa5], WriteMode::Default)?;
    assert_eq!(watched.next().as_deref(), Some(&[0xa5][..]));
    let mut marker = [0];
    ch.read_exact(&mut marker, limit)?;
    assert_eq!(marker, [0xa5]);
    ch.clear_read_buffer()?;
    assert_eq!(ch.try_read(&mut [0])?, 0);
    let data: Vec<u8> = (0..=255).collect();
    assert_eq!(WriteMode::CustomFlow as i32, 1000);
    ch.set_custom_flow(CustomFlowConfig {
        initial_credits: 256,
        initial_mtu: Some(64),
        controller: Arc::new(Flow),
    })?;
    ch.write(&data, WriteMode::CustomFlow)?;
    let mut reply = [0; 256];
    assert_eq!(ch.read(&mut reply[..1], Some(limit))?, 1);
    ch.read_exact(&mut reply[1..], limit)?;
    assert_eq!(reply.as_slice(), data);
    let mut copy = Vec::new();
    while copy.len() < data.len() {
        copy.extend_from_slice(&watched.next().ok_or("watch ended")?);
    }
    assert_eq!(copy, data);
    ch.close()?;
    Ok(())
}
