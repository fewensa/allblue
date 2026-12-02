use super::{available, LIMIT};
use allblue_ble::{
    backend::LinuxBluezBackend, BleBackend, BleChannelDriver, BleEndpoint, BleProfile,
    CustomProfile, MacExtractor, WritePropertyMode,
};
use allblue_classic::{backend::NativeBackend, ClassicChannelDriver, ClassicEndpoint};
use allblue_core::{CustomFlowConfig, FlowController, FlowDecision, WriteMode};
use allblue_hwsim::{bus::linux_vhci_bluez::*, twins::*};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Flow;
impl FlowController for Flow {
    fn parse_flow_packet(&self, data: &[u8]) -> FlowDecision {
        decode_custom_flow_frame(data)
            .map(|(delta, mtu)| FlowDecision {
                credit_delta: delta.into(),
                new_mtu: Some(mtu.into()),
            })
            .unwrap_or_default()
    }
}
const MAC: [u8; 6] = [0xa1, 0x1b, 0, 0, 0xff, 3];
fn acquired(bus: &BluezBus, uuid: &str, property: &str) -> BusResult<bool> {
    let objects: zbus::fdo::ManagedObjects = zbus::blocking::Proxy::new(
        bus.connection()?,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    )?
    .call("GetManagedObjects", &())?;
    for (path, interfaces) in objects {
        if !path.as_str().starts_with("/org/bluez/hci0/") {
            continue;
        }
        if let Some(props) = interfaces.get("org.bluez.GattCharacteristic1") {
            if props.get("UUID").and_then(|v| <&str>::try_from(v).ok()) == Some(uuid) {
                return Ok(props
                    .get(property)
                    .and_then(|v| bool::try_from(v).ok())
                    .unwrap_or(false));
            }
        }
    }
    Ok(false)
}
fn ble(twin: GattPeripheral, size: usize) -> BusResult<()> {
    let sockets = match &twin {
        GattPeripheral::Fsc(t) => Some((t.write_uuid(), t.notify_uuid())),
        GattPeripheral::Custom(t) => Some((t.write_uuid(), t.notify_uuid())),
        _ => None,
    };
    let (name, expected_mode) = match &twin {
        GattPeripheral::Ivt(_) => ("IVT", WriteMode::IvtFf03),
        GattPeripheral::Chunked(_) => ("Chunked", WriteMode::Chunked),
        GattPeripheral::Fsc(_) => ("FSC", WriteMode::Chunked),
        GattPeripheral::Custom(_) => ("Custom", WriteMode::CustomFlow),
    };
    let extractor = match &twin {
        GattPeripheral::Ivt(_) => Some(MacExtractor::StandardBigEndian { offset: 0 }),
        GattPeripheral::Chunked(_) => Some(MacExtractor::ReversedLittleEndian { offset: 0 }),
        _ => None,
    };
    eprintln!("BLE {name}: starting virtual radios");
    let bus = BluezBus::start(RadioMode::LowEnergy)?;
    eprintln!("BLE {name}: registering the GATT application");
    let app = GattApplication::register(&bus, twin)?;
    eprintln!("BLE {name}: starting discovery");
    let address = bus.discover_peripheral(Duration::from_secs(10), || {
        eprintln!("BLE {name}: registering the advertisement");
        app.advertise()?;
        eprintln!("BLE {name}: waiting for the peripheral");
        Ok(())
    })?;
    let backend = LinuxBluezBackend::with_bus_address(bus.address());
    if let Some(extractor) = extractor {
        let ad = backend
            .devices()?
            .into_iter()
            .find(|ad| ad.id == address)
            .ok_or("virtual device missing")?;
        let (company, data) = ad
            .detail
            .manufacturer_data
            .iter()
            .find(|(id, _)| *id == DEFAULT_COMPANY_ID)
            .ok_or("manufacturer data missing")?;
        assert_eq!(
            extractor.extract(None, *company, data).map(|m| m.0),
            Some(MAC)
        );
    }
    let mut ep = BleEndpoint::new(address);
    ep.channel.ring_capacity = 2048;
    ep.channel.write_stall_timeout = Some(Duration::from_secs(5));
    if expected_mode == WriteMode::CustomFlow {
        ep.profile = BleProfile::Custom;
        ep.custom_profile = Some(CustomProfile {
            service_uuid: CUSTOM_FLOW_SERVICE_UUID.parse()?,
            write_uuid: CUSTOM_FLOW_WRITE_UUID.parse()?,
            notify_uuid: Some(CUSTOM_FLOW_NOTIFY_UUID.parse()?),
            flow_uuid: Some(CUSTOM_FLOW_CTRL_UUID.parse()?),
            write_property: WritePropertyMode::WithoutResponse,
        });
        ep.channel.write_mode = WriteMode::CustomFlow;
        ep.channel.custom_flow = Some(CustomFlowConfig {
            initial_credits: 0,
            initial_mtu: None,
            controller: Arc::new(Flow),
        });
    }
    eprintln!("BLE {name}: opening the channel and subscribing");
    let channel = BleChannelDriver::open(&backend, ep)?;
    let driver = channel
        .driver_as::<BleChannelDriver>()
        .ok_or("missing BLE driver")?;
    assert_eq!(driver.profile().write_mode, expected_mode);
    let watch = channel.watch();
    // Overflow acknowledges that the final stale byte reached the read queue.
    let stale = vec![0x5a; 2049];
    eprintln!("BLE {name}: writing stale data");
    channel.write(&stale, WriteMode::Default)?;
    eprintln!("BLE {name}: waiting for the stale echo");
    let deadline = Instant::now() + LIMIT;
    while channel.dropped_inbound_bytes() == 0 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    eprintln!("BLE {name}: clearing the read buffer");
    channel.clear_read_buffer();
    let mut observed = vec![0; stale.len()];
    assert_eq!(channel.try_read(&mut observed)?, 0);
    assert_eq!(watch.try_read(&mut observed)?, stale.len());
    assert_eq!(observed, stale);
    let frame: Vec<_> = (0..size)
        .map(|i| (i.wrapping_mul(17) ^ (i >> 8)) as u8)
        .collect();
    eprintln!("BLE {name}: writing and reading {size} bytes");
    for data in frame.chunks(2048) {
        channel.write(data, WriteMode::Default)?;
        let mut read = vec![0; data.len()];
        channel.read_exact(&mut read, LIMIT)?;
        assert_eq!(read, data);
        let deadline = Instant::now() + LIMIT;
        let mut n = 0;
        while n < read.len() {
            n += watch.try_read(&mut read[n..])?;
            assert!(Instant::now() < deadline);
        }
        assert_eq!(read, data);
    }
    if let Some((write, notify)) = sockets {
        eprintln!("BLE {name}: checking acquired sockets and MTU");
        assert!(acquired(&bus, write, "WriteAcquired")?);
        assert!(acquired(&bus, notify, "NotifyAcquired")?);
        assert!(driver.negotiated_mtu() > 23);
    }
    eprintln!("BLE {name}: checking the peripheral payload");
    app.inspect(|t| {
        let payload = match t {
            GattPeripheral::Ivt(t) => {
                assert!(t.cccd_order_valid());
                assert_eq!(t.cccd_enable_history(), [IVT_FLOW_UUID, IVT_NOTIFY_UUID]);
                assert_eq!(t.current_mtu(), 128);
                t.received_payload()
            }
            GattPeripheral::Chunked(t) => t.received_payload(),
            GattPeripheral::Fsc(t) => {
                assert!(t.att_mtu() > 23);
                t.received_payload()
            }
            GattPeripheral::Custom(t) => {
                assert!(t.cccd_order_valid());
                t.received_payload()
            }
        };
        assert_eq!(&payload[..stale.len()], stale);
        assert_eq!(&payload[stale.len()..], frame);
    })?;
    eprintln!("BLE {name}: closing the channel");
    channel.close()?;
    eprintln!("BLE {name}: releasing the application and radios");
    Ok(())
}
fn spp(uuid: &str) -> BusResult<()> {
    eprintln!("SPP {uuid}: starting virtual radios");
    let bus = BluezBus::start(RadioMode::Dual)?;
    eprintln!("SPP {uuid}: registering the profile");
    let profile = SppProfile::register(&bus, uuid, SppRfcommTwin::new("ALLBlue", [0; 6], 9))?;
    let mut ep = ClassicEndpoint::new(bus.peripheral_address()?);
    ep.secure = false;
    ep.spp_uuid = uuid.parse()?;
    eprintln!("SPP {uuid}: opening the channel");
    let ch = ClassicChannelDriver::open(&NativeBackend::default(), ep)?;
    let data: Vec<_> = (0..2 * 1024 * 1024usize)
        .map(|i| (i ^ (i >> 8)) as u8)
        .collect();
    eprintln!("SPP {uuid}: writing and reading the payload");
    let writer = ch.clone();
    std::thread::scope(|scope| -> BusResult<()> {
        let tx = scope.spawn(|| writer.write(&data, WriteMode::Default));
        for part in data.chunks(8192) {
            let mut buf = vec![0; part.len()];
            ch.read_exact(&mut buf, LIMIT)?;
            assert_eq!(buf, part);
        }
        tx.join().map_err(|_| "RFCOMM writer panicked")??;
        Ok(())
    })?;
    eprintln!("SPP {uuid}: disconnecting the peripheral");
    super::unplug(&ch, || {
        profile.disconnect();
        Ok(())
    })?;
    Ok(())
}

#[test]
fn bluez_gatt_and_rfcomm() -> BusResult<()> {
    if !available("BlueZ", prerequisites()).map_err(|e| e.to_string())? {
        return Ok(());
    }
    let mut ivt = IvtFf00WithFf03Twin::new(IvtFf03Config {
        mac: MAC,
        strict_cccd_order: true,
        replenish: CreditReplenishPolicy::StallOnce {
            stall_after_packets: 4,
            stall_ticks: 8,
            post_stall_mtu: Some(128),
            post_stall_grant: 4,
            steady_grant: 4,
        },
        ..Default::default()
    });
    ivt.set_echo_on_ff01(true);
    ble(GattPeripheral::Ivt(ivt), 256 * 1024)?;
    let mut chunked = IvtFf00NoFf03Twin::new("ALLBlue", MAC, MacByteOrder::LittleEndian, 517);
    chunked.set_echo_on_ff01(true);
    ble(GattPeripheral::Chunked(chunked), 128 * 1024)?;
    let mut fsc = FscUartTwin::new(FscLayout::SplitTxRx);
    fsc.set_echo_enabled(true);
    ble(GattPeripheral::Fsc(fsc), 8192)?;
    let mut custom = CustomFlow1000Twin::new(4, 128);
    custom.set_echo_enabled(true);
    ble(GattPeripheral::Custom(custom), 8192)?;
    for uuid in [SPP_STANDARD_UUID, SPP_CUSTOM_VENDOR_UUID] {
        spp(uuid)?;
    }
    Ok(())
}
