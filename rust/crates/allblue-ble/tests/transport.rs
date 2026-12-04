use allblue_ble::{
    backend::mock::{MockBleBackend, MockConnection, MockPeripheral},
    *,
};
use allblue_core::{
    Channel, CustomFlowConfig, ErrorCode, FlowController, FlowDecision, Result, WriteMode,
};
use std::sync::{mpsc, Arc};
use std::{thread, time::Duration};

const LIMIT: Duration = Duration::from_secs(3);
const SERVICE: Uuid = Uuid::assigned(0xff00);
const DATA: Uuid = Uuid::assigned(0xff01);
const WRITE: Uuid = Uuid::assigned(0xff02);
const FLOW: Uuid = Uuid::assigned(0xff03);

fn peripheral(flow: bool) -> MockPeripheral {
    let device = Advertisement {
        id: "one".into(),
        name: None,
        detail: BleDetail {
            rssi: -62,
            connectable: true,
            service_uuids: vec![SERVICE.to_string()],
            manufacturer_data: vec![],
            ..Default::default()
        },
    };
    let mut characteristics = vec![
        Characteristic {
            uuid: DATA,
            properties: 16,
        },
        Characteristic {
            uuid: WRITE,
            properties: 4,
        },
    ];
    if flow {
        characteristics.push(Characteristic {
            uuid: FLOW,
            properties: 16,
        });
    }
    MockPeripheral::new(
        device,
        vec![DiscoveredService {
            uuid: SERVICE,
            characteristics,
        }],
    )
}

fn endpoint() -> BleEndpoint {
    let mut ep = BleEndpoint::new("one");
    ep.channel.write_stall_timeout = Some(LIMIT);
    ep
}

fn link(backend: &MockBleBackend) -> Arc<MockConnection> {
    backend
        .last_connection()
        .unwrap_or_else(|| panic!("Missing connection"))
}

fn profile(ch: &Channel) -> &ResolvedProfile {
    ch.driver_as::<BleChannelDriver>()
        .unwrap_or_else(|| panic!("Missing BLE driver"))
        .profile()
}

#[test]
fn packet_watcher_includes_flow_without_adding_credits_to_byte_stream() -> Result<()> {
    let backend = MockBleBackend::new(peripheral(true));
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    let packets = ch.watch_packets();
    let link = link(&backend);
    for (uuid, data) in [(FLOW, &[1, 2][..]), (DATA, &[3, 4, 5][..])] {
        link.notify(SERVICE, uuid, data)?;
    }
    for (uuid, data) in [(FLOW, &[1, 2][..]), (DATA, &[3, 4, 5][..])] {
        let packet = packets
            .try_next()?
            .ok_or_else(allblue_core::Error::timeout)?;
        assert_eq!(packet.data, data);
        assert_eq!(packet.source.map(|s| s.characteristic_uuid), Some(uuid.0));
    }
    let mut bytes = [0; 5];
    assert_eq!(ch.try_read(&mut bytes)?, 3);
    assert_eq!(&bytes[..3], &[3, 4, 5]);
    Ok(())
}

#[test]
fn initial_flow_cccd_burst_sets_credit_and_peer_mtu_before_data_is_enabled() -> Result<()> {
    let mut p = peripheral(true);
    p.on_subscribe.insert(FLOW, vec![vec![2, 9, 0], vec![1, 2]]);
    p.on_subscribe.insert(DATA, vec![vec![42]]);
    let backend = MockBleBackend::new(p);
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    let link = link(&backend);
    assert_eq!(profile(&ch).write_mode, WriteMode::IvtFf03);
    assert_eq!(link.subscriptions(), [FLOW, DATA]);
    let mut reply = [0; 8];
    assert_eq!(ch.try_read(&mut reply)?, 1);
    assert_eq!(reply[0], 42);
    ch.write(&[7; 16], WriteMode::Default)?;
    ch.close()?;
    assert_eq!(link.writes(), [vec![7; 9], vec![7; 7]]);
    Ok(())
}

#[test]
fn missing_ff03_uses_os_readiness_and_fresh_att_mtu_without_credit() -> Result<()> {
    let mut p = peripheral(false);
    p.write_slots = Some(1);
    let backend = MockBleBackend::new(p);
    let mut ep = endpoint();
    ep.profile = BleProfile::IvtFf00;
    ep.channel.write_mode = WriteMode::IvtFf03;
    let ch = BleChannelDriver::open(&backend, ep)?;
    let link = link(&backend);
    assert_eq!(link.subscriptions(), [DATA]);
    assert_eq!(profile(&ch).write_mode, WriteMode::Chunked);
    let driver = ch
        .driver_as::<BleChannelDriver>()
        .unwrap_or_else(|| panic!("Missing driver"));
    assert_eq!(driver.read_rssi()?, -62);
    let writer = thread::spawn(move || ch.write(&[9; 100], WriteMode::Default));
    assert!(link.wait_for_readiness_checks(2, LIMIT));
    assert_eq!(link.writes(), [vec![9; 20]]);
    link.set_att_mtu(63);
    link.set_write_slots(None);
    writer
        .join()
        .unwrap_or_else(|_| panic!("Writer panicked"))?;
    assert_eq!(link.writes(), [vec![9; 20], vec![9; 60], vec![9; 20]]);
    Ok(())
}

struct CustomCredits;
impl FlowController for CustomCredits {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
        match packet {
            [0xaa, count, limit] => FlowDecision {
                credit_delta: i32::from(*count),
                new_mtu: Some(usize::from(*limit)),
            },
            _ => FlowDecision::default(),
        }
    }
}

#[test]
fn custom_flow_routes_early_credits_to_the_configured_controller() -> Result<()> {
    let mut ep = endpoint();
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: SERVICE,
        write_uuid: WRITE,
        notify_uuid: Some(DATA),
        flow_uuid: Some(FLOW),
        write_property: WritePropertyMode::WithoutResponse,
    });
    ep.channel.write_mode = WriteMode::CustomFlow;
    ep.channel.custom_flow = Some(CustomFlowConfig {
        initial_credits: 0,
        initial_mtu: None,
        controller: Arc::new(CustomCredits),
    });
    let mut p = peripheral(true);
    p.on_subscribe.insert(FLOW, vec![vec![0xaa, 3, 7]]);
    let backend = MockBleBackend::new(p);
    let ch = BleChannelDriver::open(&backend, ep)?;
    assert_eq!(profile(&ch).write_mode as i32, 1000);
    ch.write(&[1; 17], WriteMode::Default)?;
    assert_eq!(link(&backend).subscriptions(), [FLOW, DATA]);
    assert_eq!(
        link(&backend).writes(),
        [vec![1; 7], vec![1; 7], vec![1; 3]]
    );
    Ok(())
}

#[test]
fn subscription_failure_closes_the_partially_open_connection() {
    let mut p = peripheral(true);
    p.reject_subscription = Some(DATA);
    let backend = MockBleBackend::new(p);
    let error = BleChannelDriver::open(&backend, endpoint())
        .err()
        .unwrap_or_else(|| panic!("Open succeeded"));
    assert_eq!(error.code(), ErrorCode::Io);
    let link = link(&backend);
    assert_eq!(link.subscriptions(), [FLOW]);
    assert!(link.is_closed());
    assert!(link.notify(SERVICE, FLOW, &[1, 10]).is_err());
}

#[test]
fn watch_and_read_exact_receive_independent_copies_of_notifications() -> Result<()> {
    let backend = MockBleBackend::new(peripheral(false));
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    let link = link(&backend);
    let mut first = ch.open_doorbell_watcher(10000, None)?;
    let mut second = ch.open_doorbell_watcher(10000, None)?;
    for seq in 0u16..10000 {
        if seq == 5000 {
            ch.clear_read_buffer();
        }
        link.notify(SERVICE, DATA, &seq.to_le_bytes())?;
    }
    let mut reply = vec![0; 10000];
    ch.read_exact(&mut reply, LIMIT)?;
    assert_eq!(
        reply,
        (5000u16..10000)
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    );
    ch.close()?;
    for seq in 0u16..10000 {
        let expected = Some(seq.to_le_bytes().to_vec());
        assert_eq!(first.next(), expected);
        assert_eq!(second.next(), expected);
    }
    Ok(())
}

#[test]
fn link_loss_wakes_a_credit_stalled_writer_reader_and_watcher() -> Result<()> {
    let backend = MockBleBackend::new(peripheral(true));
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    let link = link(&backend);
    let mut watcher = ch.watch();
    let (done, events) = mpsc::channel();
    let writer = ch.clone();
    let written = done.clone();
    thread::spawn(move || {
        let r = writer.write(&vec![0; 1024 * 1024], WriteMode::Default);
        let _ = written.send(r.is_err_and(|e| e.code() == ErrorCode::Disconnected));
    });
    let read = done.clone();
    thread::spawn(move || {
        let r = ch.read_exact(&mut [0], LIMIT);
        let _ = read.send(r.is_err_and(|e| e.code() == ErrorCode::Disconnected));
    });
    thread::spawn(move || {
        let _ = done.send(watcher.next().is_none());
    });
    assert!(link.wait_for_readiness_checks(1, LIMIT));
    assert!(link.writes().is_empty());
    link.disconnect();
    for _ in 0..3 {
        assert_eq!(events.recv_timeout(Duration::from_secs(1)), Ok(true));
    }
    Ok(())
}

#[test]
fn four_mib_transfer_respects_queue_credit_and_att_mtu_changes_until_close() -> Result<()> {
    let mut p = peripheral(true);
    p.write_slots = Some(1);
    p.on_subscribe.insert(FLOW, vec![vec![1, 1]]);
    let backend = MockBleBackend::new(p);
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    let link = link(&backend);
    let bytes: Vec<_> = (0..4 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let payload = bytes.clone();
    let writer = thread::spawn(move || {
        ch.write(&payload, WriteMode::Default)?;
        ch.close()
    });
    for (checks, mtu) in [(2, 185), (3, 517), (4, 128)] {
        assert!(link.wait_for_readiness_checks(checks, LIMIT));
        link.set_att_mtu(mtu);
        link.notify(SERVICE, FLOW, &[1, 1])?;
        link.set_write_slots(Some(1));
    }
    assert!(link.wait_for_readiness_checks(5, LIMIT));
    link.set_write_slots(None);
    for _ in 0..132 {
        link.notify(SERVICE, FLOW, &[1, 255])?;
    }
    writer
        .join()
        .unwrap_or_else(|_| panic!("Writer panicked"))?;
    assert!(link.is_closed());
    let writes = link.writes();
    assert_eq!(
        writes[..4].iter().map(Vec::len).collect::<Vec<_>>(),
        [20, 182, 512, 125]
    );
    assert!(writes[4..].iter().all(|p| p.len() <= 125));
    assert_eq!(writes.concat(), bytes);
    Ok(())
}

#[test]
fn single_packet_rejects_an_oversize_write_before_transmission() -> Result<()> {
    let backend = MockBleBackend::new(peripheral(false));
    let ch = BleChannelDriver::open(&backend, endpoint())?;
    assert_eq!(
        ch.write(&[0; 21], WriteMode::SinglePacket)
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::PacketTooBig)
    );
    ch.write(&[1; 20], WriteMode::SinglePacket)?;
    assert_eq!(link(&backend).writes(), [vec![1; 20]]);
    Ok(())
}

#[test]
fn combined_characteristic_reads_are_independent_of_notifications() -> Result<()> {
    let mut device = peripheral(false);
    device.att_mtu = 517;
    device.services[0].characteristics[1].properties |=
        Characteristic::READ | Characteristic::NOTIFY;
    let backend = MockBleBackend::new(device);
    let mut ep = endpoint().with_preferred_mtu(100);
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: SERVICE,
        write_uuid: WRITE,
        notify_uuid: Some(WRITE),
        flow_uuid: None,
        write_property: WritePropertyMode::Auto,
    });
    let ch = BleChannelDriver::open(&backend, ep)?;
    let link = link(&backend);
    let drv = ch
        .driver_as::<BleChannelDriver>()
        .ok_or_else(allblue_core::Error::disconnected)?;
    assert_eq!(drv.negotiated_mtu(), 100);
    assert_eq!(link.subscriptions(), [WRITE]);
    let packets = ch.watch_packets();
    for data in [&[1, 2][..], &[3, 4, 5]] {
        link.notify(SERVICE, WRITE, data)?;
    }
    for data in [vec![1, 2], vec![3, 4, 5]] {
        assert_eq!(
            packets.try_next()?,
            Some(allblue_core::Packet {
                data,
                source: Some(allblue_core::PacketSource {
                    service_uuid: SERVICE.0,
                    characteristic_uuid: WRITE.0
                }),
                ..Default::default()
            })
        );
    }
    assert_eq!(
        drv.read_characteristic(SERVICE, WRITE, Duration::ZERO)
            .err()
            .unwrap_or_else(|| panic!("Expected an error"))
            .code(),
        ErrorCode::Timeout
    );
    assert_eq!(
        drv.read_characteristic(SERVICE, FLOW, LIMIT)
            .err()
            .unwrap_or_else(|| panic!("Expected an error"))
            .code(),
        ErrorCode::NotFound
    );
    link.set_read_value(SERVICE, WRITE, b"response".to_vec());
    assert_eq!(drv.read_characteristic(SERVICE, WRITE, LIMIT)?, b"response");
    Ok(())
}

#[test]
fn select_service_in_declaration_order_and_override_individual_writes() -> Result<()> {
    let mut p = peripheral(false);
    let primary = Uuid::assigned(0xabcd);
    let secondary = Uuid::assigned(0xab02);
    p.services.insert(
        0,
        DiscoveredService {
            uuid: primary,
            characteristics: vec![
                Characteristic {
                    uuid: DATA,
                    properties: 0x18,
                },
                Characteristic {
                    uuid: secondary,
                    properties: 0x04,
                },
            ],
        },
    );
    let backend = MockBleBackend::new(p);
    let default = BleChannelDriver::open(&backend, endpoint())?;
    assert_eq!(profile(&default).service_uuid, SERVICE);
    default.close()?;
    let mut ep = endpoint();
    ep.service_selection_order = BleServiceSelectionOrder::DeclarationOrder;
    let ch = BleChannelDriver::open(&backend, ep)?;
    assert_eq!(profile(&ch).service_uuid, primary);
    for (uuid, response, byte) in [(DATA, true, 1), (secondary, false, 2)] {
        BleChannelDriver::write_characteristic(
            &ch,
            &[byte],
            BleWriteRequest {
                characteristic_uuid: Some(uuid),
                with_response: Some(response),
                mode: WriteMode::SinglePacket,
            },
        )?;
    }
    assert_eq!(link(&backend).writes(), [vec![1], vec![2]]);
    Ok(())
}

#[test]
fn ordered_candidates_and_optional_service_read_use_the_connection_table() -> Result<()> {
    let mut peripheral = peripheral(true);
    let status = Uuid::assigned(0x2a19);
    let fsc = Uuid::assigned(0xfff0);
    peripheral.services.push(DiscoveredService {
        uuid: fsc,
        characteristics: vec![
            Characteristic {
                uuid: Uuid::assigned(0xfff1),
                properties: Characteristic::WRITE,
            },
            Characteristic {
                uuid: Uuid::assigned(0xfff2),
                properties: Characteristic::NOTIFY,
            },
            Characteristic {
                uuid: status,
                properties: Characteristic::READ,
            },
        ],
    });
    let candidates = vec![
        BleProfileCandidate {
            service: BleUuidMatch::exact("ff00")?,
            write: BleUuidMatch::exact("ff02")?,
            notify: Some(BleUuidMatch::exact("ff01")?),
            flow: Some(BleUuidMatch::exact("ff03")?),
        },
        BleProfileCandidate {
            service: BleUuidMatch::prefix("0000FFF0-")?,
            write: BleUuidMatch::pattern("0000fff?-*")?,
            notify: Some(BleUuidMatch::exact("fff2")?),
            flow: None,
        },
    ];
    let mut ep = endpoint();
    ep.profile_candidates = candidates;
    let backend = MockBleBackend::new(peripheral.clone());
    let channel = BleChannelDriver::open(&backend, ep.clone())?;
    let capability =
        BleChannel::from_channel(&channel).ok_or_else(allblue_core::Error::disconnected)?;
    assert_eq!(capability.profile_info()?.service_uuid, SERVICE);
    let connection = link(&backend);
    connection.set_read_value(fsc, status, vec![7; 512]);
    assert_eq!(
        capability.read_characteristic(status, None, LIMIT)?,
        [7; 512]
    );
    let changes = capability.watch_mtu()?;
    assert_eq!(changes.next(LIMIT)?.att_mtu, Some(23));
    connection.set_att_mtu(100);
    connection.notify(SERVICE, FLOW, &[2, 8, 0])?;
    assert_eq!(changes.next(LIMIT)?.effective_payload, 8);
    assert_eq!(capability.mtu()?.att_mtu, Some(100));
    changes.cancel();
    assert_eq!(
        changes.next(LIMIT).err().map(|e| e.code()),
        Some(ErrorCode::Cancelled)
    );
    channel.close()?;
    assert!(capability.mtu().is_err());
    peripheral.services.remove(0);
    let found = resolve_gatt_profile(&peripheral.services, &ep)?;
    assert_eq!(
        (found.service_uuid, found.write_uuid, found.notify_uuid),
        (fsc, Uuid::assigned(0xfff1), Some(Uuid::assigned(0xfff2)))
    );
    peripheral.services[0].characteristics.push(Characteristic {
        uuid: Uuid::assigned(0xfff3),
        properties: Characteristic::WRITE,
    });
    assert_eq!(
        resolve_gatt_profile(&peripheral.services, &ep)
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    Ok(())
}

#[test]
fn close_and_cancel_wake_pacing_before_the_second_submission() -> Result<()> {
    for cancel in [true, false] {
        let backend = MockBleBackend::new(peripheral(false));
        let mut ep = endpoint();
        ep.inter_chunk_delay = Duration::from_secs(30);
        let ch = BleChannelDriver::open(&backend, ep)?;
        let link = link(&backend);
        let sender = ch.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(sender.write(&[7; 50], WriteMode::Chunked));
        });
        let start = std::time::Instant::now();
        while link.writes().is_empty() && start.elapsed() < LIMIT {
            thread::yield_now();
        }
        assert_eq!(link.writes(), [vec![7; 20]]);
        if cancel {
            ch.cancel_writes();
        } else {
            ch.close()?;
        }
        let error = rx
            .recv_timeout(LIMIT)
            .ok()
            .and_then(Result::err)
            .ok_or_else(allblue_core::Error::timeout)?;
        assert_eq!(
            (error.code(), error.bytes_written()),
            (
                if cancel {
                    ErrorCode::Cancelled
                } else {
                    ErrorCode::Disconnected
                },
                20
            )
        );
        assert_eq!(link.writes(), [vec![7; 20]]);
        if cancel {
            ch.write(&[9], WriteMode::Chunked)?;
            ch.close()?;
        }
    }
    Ok(())
}
