use allblue_hwsim::{
    bus::{
        linux_uhid::{HidPeripheral, UhidVirtualDevice},
        linux_usbip_server::{UsbIpServer, UsbPeripheral},
        linux_vhci_bluez::{
            prerequisites, BluezBus, GattApplication, GattPeripheral, RadioMode, SppProfile,
        },
    },
    twins::*,
};
use std::{env, ffi::OsString, process::Command, time::Duration};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const LIMIT: Duration = Duration::from_secs(10);

fn invoke(args: &[OsString], kind: &str, settings: &[(&str, String)]) -> Result<()> {
    eprintln!("Checking {kind} twin");
    let status = Command::new(&args[0])
        .args(&args[1..])
        .env("VHIL_CASE", kind)
        .envs(settings.iter().map(|(k, v)| (k, v)))
        .status()?;
    if !status.success() {
        return Err(format!("{kind} driver exited with {status}").into());
    }
    Ok(())
}

pub fn exercise(args: &[OsString]) -> Result<()> {
    let create = env::var("VHIL_KERNEL_BUSES")
        .or_else(|_| env::var("ALLBLUE_VHIL_REQUIRE_ALL"))
        .as_deref()
        == Ok("1");
    for (kind, keys) in [
        ("ble", &["VHIL_BLE_ADDR"][..]),
        ("spp", &["VHIL_SPP_ADDR"][..]),
        ("usb", &["VHIL_USB_VID", "VHIL_USB_PID"][..]),
        ("hid", &["VHIL_HID_VID", "VHIL_HID_PID"][..]),
    ] {
        let count = keys.iter().filter(|k| env::var_os(k).is_some()).count();
        if count != 0 {
            if count != keys.len() {
                return Err(format!("incomplete {kind} identifiers").into());
            }
            let mut settings = Vec::new();
            for key in keys
                .iter()
                .copied()
                .filter(|_| kind == "usb" || kind == "hid")
            {
                let value = env::var(key)?;
                let id = if let Some(hex) = value
                    .strip_prefix("0x")
                    .or_else(|| value.strip_prefix("0X"))
                {
                    u16::from_str_radix(hex, 16)?
                } else {
                    value.parse()?
                };
                settings.push((key, id.to_string()));
            }
            invoke(args, kind, &settings)?;
        } else if create {
            provision(args, kind)?;
            if kind == "spp" {
                provision(args, "rfcomm")?;
            }
        }
    }
    Ok(())
}

fn provision(args: &[OsString], kind: &str) -> Result<()> {
    match kind {
        "ble" => {
            prerequisites()?;
            let bus = BluezBus::start(RadioMode::LowEnergy)?;
            let mut twin = IvtFf00WithFf03Twin::new(Default::default());
            twin.set_echo_on_ff01(true);
            let app = GattApplication::register(&bus, GattPeripheral::Ivt(twin))?;
            let address = bus.discover_peripheral(LIMIT, || app.advertise())?;
            invoke(
                args,
                kind,
                &[
                    ("VHIL_BLE_ADDR", address),
                    ("DBUS_SYSTEM_BUS_ADDRESS", bus.address().into()),
                ],
            )
        }
        "spp" | "rfcomm" => {
            prerequisites()?;
            let bus = BluezBus::start(RadioMode::Dual)?;
            // The direct-channel fixture does not advertise standard SPP. Dropping the
            // endpoint's channel in any binding makes the default SDP lookup fail.
            let (uuid, channel) = if kind == "rfcomm" {
                ("e44a534a-5903-4f82-ac9d-23f908f3aa35", 17)
            } else {
                (SPP_STANDARD_UUID, 9)
            };
            let _profile =
                SppProfile::register(&bus, uuid, SppRfcommTwin::new("ALLBlue", [0; 6], channel))?;
            let mut settings = vec![
                ("VHIL_SPP_ADDR", bus.peripheral_address()?),
                ("DBUS_SYSTEM_BUS_ADDRESS", bus.address().into()),
            ];
            if kind == "rfcomm" {
                settings.push(("VHIL_RFCOMM_CHANNEL", channel.to_string()));
            }
            invoke(args, "spp", &settings)
        }
        "usb" => {
            let mut twin = UsbPrinter0x07Twin::new("VHIL-USB");
            twin.set_echo_enabled(true);
            let server = UsbIpServer::start(vec![UsbPeripheral::Printer(twin)])?;
            let port = server.attach(0)?;
            port.wait_usbfs(LIMIT)?;
            invoke(
                args,
                kind,
                &[
                    ("VHIL_USB_VID", DEFAULT_PRINTER_VID.to_string()),
                    ("VHIL_USB_PID", DEFAULT_PRINTER_PID.to_string()),
                ],
            )
        }
        "hid" => {
            let mut twin = HidUnnumbered0x00Twin::new("VHIL-HID");
            twin.set_echo_output_to_input(true);
            let wire = UhidVirtualDevice::open(HidPeripheral::Unnumbered(twin))?;
            wire.wait_hidraw(LIMIT)?;
            invoke(
                args,
                kind,
                &[
                    ("VHIL_HID_VID", HID_DEFAULT_VID.to_string()),
                    ("VHIL_HID_PID", HID_UNNUMBERED_PID.to_string()),
                ],
            )
        }
        _ => unreachable!(),
    }
}
