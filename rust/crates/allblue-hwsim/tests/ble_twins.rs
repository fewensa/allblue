use allblue_core::{
    next_chunk, CustomFlowConfig, Error, ErrorCode, FlowController, FlowDecision, FlowGate,
    RawDriver, Transport, WriteMode,
};
use allblue_hwsim::twins::{
    decode_custom_flow_frame, encode_custom_flow_frame, encode_ff03_credit, encode_ff03_mtu,
    extract_manufacturer_mac, CreditReplenishPolicy, CustomFlow1000Twin, FragmentationPattern,
    FscLayout, FscUartTwin, IvtFf00NoFf03Twin, IvtFf00WithFf03Twin, IvtFf03Config, MacByteOrder,
    TwinError, BLE_PROFILE_CUSTOM, CCCD_NOTIFY_ENABLE, CUSTOM_FLOW_CTRL_UUID,
    CUSTOM_FLOW_NOTIFY_UUID, FSC_COMBINED_UUID, FSC_NOTIFY_UUID, FSC_SERVICE_UUID, FSC_WRITE_UUID,
    IVT_FLOW_UUID, IVT_NOTIFY_UUID, IVT_SERVICE_UUID, WRITE_MODE_CHUNKED, WRITE_MODE_CUSTOM_FLOW,
};
use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const NOW: Option<Duration> = Some(Duration::ZERO);

struct CustomFlow1000Controller;

impl FlowController for CustomFlow1000Controller {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
        match decode_custom_flow_frame(packet) {
            Some((credits, mtu)) => FlowDecision {
                credit_delta: i32::from(credits),
                new_mtu: Some(usize::from(mtu)),
            },
            None => FlowDecision::default(),
        }
    }
}

struct FnDriver<F: Fn(&[u8]) -> Result<(), TwinError> + Send + Sync + 'static> {
    write_fn: F,
}

impl<F: Fn(&[u8]) -> Result<(), TwinError> + Send + Sync + 'static> RawDriver for FnDriver<F> {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Ble)
    }
    fn max_packet_size(&self) -> usize {
        512
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> allblue_core::Result<usize> {
        (self.write_fn)(bytes)
            .map(|()| bytes.len())
            .map_err(|err| Error::new(ErrorCode::Io, err.to_string()))
    }
    fn close(&self) -> allblue_core::Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[test]
fn ivt_ff03_cccd_ordering_initial_burst_and_race_detection() -> Result<(), TwinError> {
    let mut good = IvtFf00WithFf03Twin::new(IvtFf03Config::default());
    good.write_cccd(IVT_FLOW_UUID, CCCD_NOTIFY_ENABLE)?;
    good.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    assert!(good.cccd_order_valid());
    assert!(!good.cccd_race_detected());
    assert_eq!(
        good.cccd_enable_history(),
        &[IVT_FLOW_UUID, IVT_NOTIFY_UUID]
    );

    let burst = good.drain_notifications();
    assert_eq!(burst.len(), 2);
    assert_eq!(burst[0].characteristic_uuid, IVT_FLOW_UUID);
    assert_eq!(burst[0].payload, encode_ff03_mtu(182));
    assert_eq!(burst[0].payload, [0x02, 0xB6, 0x00]);
    assert_eq!(burst[1].characteristic_uuid, IVT_FLOW_UUID);
    assert_eq!(burst[1].payload, encode_ff03_credit(4));
    assert_eq!(burst[1].payload, [0x01, 0x04]);

    let mut strict = IvtFf00WithFf03Twin::new(IvtFf03Config {
        strict_cccd_order: true,
        ..IvtFf03Config::default()
    });
    assert_eq!(
        strict.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE),
        Err(TwinError::CccdOrderViolation {
            expected: IVT_FLOW_UUID,
            got: IVT_NOTIFY_UUID,
        })
    );
    assert!(strict.cccd_race_detected());
    assert!(!strict.cccd_order_valid());
    Ok(())
}

#[test]
fn ivt_ff03_credit_stall_mtu_shrink_and_flow_gate_parity() -> Result<(), Box<dyn std::error::Error>>
{
    let twin = Arc::new(Mutex::new(IvtFf00WithFf03Twin::new(IvtFf03Config {
        replenish: CreditReplenishPolicy::StallOnce {
            stall_after_packets: 4,
            stall_ticks: 3,
            post_stall_mtu: Some(128),
            post_stall_grant: 4,
            steady_grant: 4,
        },
        ..IvtFf03Config::default()
    })));
    let gate = FlowGate::new(true, 0, None);
    {
        let mut guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
        guard.write_cccd(IVT_FLOW_UUID, CCCD_NOTIFY_ENABLE)?;
        guard.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
        for note in guard.drain_notifications() {
            gate.on_flow_frame(&note.payload);
        }
    }

    let driver = FnDriver {
        write_fn: {
            let twin = twin.clone();
            move |chunk: &[u8]| {
                twin.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .write_ff02(chunk)
            }
        },
    };

    let payload: Vec<u8> = (0..16_384).map(|i| (i % 251) as u8).collect();
    let mut offset = 0usize;
    let mut saw_stall = false;
    while offset < payload.len() {
        match gate.reserve(WriteMode::IvtFf03, NOW) {
            Ok(permit) => {
                let peer_mtu = permit.peer_mtu();
                let chunk = next_chunk(
                    &payload[offset..],
                    WriteMode::IvtFf03,
                    driver.max_packet_size(),
                    None,
                    peer_mtu,
                )?;
                offset += permit.write_packet(&driver, chunk)?;
                let notes = twin
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .drain_notifications();
                for note in notes {
                    if note.characteristic_uuid == IVT_FLOW_UUID {
                        gate.on_flow_frame(&note.payload);
                    }
                }
            }
            Err(err) if err.code() == ErrorCode::Timeout => {
                let mut guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
                assert!(guard.is_stalled());
                saw_stall = true;
                assert_eq!(guard.write_ff02(&[0x55]), Err(TwinError::CreditExhausted));
                while guard.is_stalled() {
                    guard.advance_tick()?;
                }
                let frames = guard.drain_notifications();
                assert_eq!(frames[0].payload, [0x02, 0x80, 0x00]); // 128 B MTU shrink
                assert_eq!(frames[1].payload, [0x01, 0x04]); // 4 credits replenished
                for note in frames {
                    gate.on_flow_frame(&note.payload);
                }
            }
            Err(err) => return Err(err.into()),
        }
    }
    let guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(saw_stall);
    assert_eq!(guard.current_mtu(), 128);
    assert_eq!(guard.received_payload(), payload.as_slice());
    Ok(())
}

#[test]
fn ivt_ff03_manufacturer_mac_endianness_and_ff01_notifications() -> Result<(), TwinError> {
    let mac = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    let be_twin = IvtFf00WithFf03Twin::new(IvtFf03Config {
        mac,
        mac_order: MacByteOrder::BigEndian,
        ..IvtFf03Config::default()
    });
    let le_twin = IvtFf00WithFf03Twin::new(IvtFf03Config {
        mac,
        mac_order: MacByteOrder::LittleEndian,
        ..IvtFf03Config::default()
    });
    assert_eq!(
        extract_manufacturer_mac(
            &be_twin.advertisement().manufacturer_data,
            MacByteOrder::BigEndian
        ),
        Some(mac)
    );
    assert_eq!(
        extract_manufacturer_mac(
            &le_twin.advertisement().manufacturer_data,
            MacByteOrder::LittleEndian
        ),
        Some(mac)
    );
    assert_ne!(
        be_twin.advertisement().manufacturer_data,
        le_twin.advertisement().manufacturer_data
    );

    let mut twin = IvtFf00WithFf03Twin::new(IvtFf03Config::default());
    twin.write_cccd(IVT_FLOW_UUID, CCCD_NOTIFY_ENABLE)?;
    twin.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    let _ = twin.drain_notifications();
    twin.register_query_response(b"STAT?".to_vec(), b"OK:READY:0000001".to_vec());
    twin.set_fragmentation(FragmentationPattern::Fixed(4));
    twin.write_ff02(b"STAT?")?;
    twin.emit_ff01_notification(b"TELEM012")?;

    let ff01_bytes: Vec<u8> = twin
        .drain_notifications()
        .into_iter()
        .filter(|n| n.characteristic_uuid == IVT_NOTIFY_UUID)
        .flat_map(|n| n.payload)
        .collect();
    assert_eq!(ff01_bytes, b"OK:READY:0000001TELEM012");

    twin.inject_disconnect();
    assert_eq!(twin.write_ff02(b"x"), Err(TwinError::Disconnected));
    Ok(())
}

#[test]
fn ivt_no_ff03_falls_back_to_chunked_without_credit_stalls() -> Result<(), TwinError> {
    let mac = [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x02];
    let mut twin = IvtFf00NoFf03Twin::new("ALLBlue-NoFF03", mac, MacByteOrder::BigEndian, 247);
    assert!(!twin.has_ff03());
    assert_eq!(twin.advertisement().service_uuids, vec![IVT_SERVICE_UUID]);
    assert_eq!(twin.expected_fallback_write_mode(), WRITE_MODE_CHUNKED);
    assert_eq!(
        twin.expected_fallback_write_mode(),
        WriteMode::Chunked as i32
    );
    assert_eq!(
        twin.write_cccd(IVT_FLOW_UUID, CCCD_NOTIFY_ENABLE),
        Err(TwinError::InvalidUuid(IVT_FLOW_UUID.to_string()))
    );

    twin.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    let payload: Vec<u8> = (0..131_072).map(|i| (i & 0xFF) as u8).collect();
    assert_eq!(
        twin.write_ff02(&payload[..245]),
        Err(TwinError::PacketTooBig { len: 245, max: 244 })
    );
    for chunk in payload.chunks(twin.max_write_payload()) {
        twin.write_ff02(chunk)?;
    }
    assert_eq!(twin.received_payload(), payload.as_slice());

    twin.emit_ff01_notification(b"ACK")?;
    let notes = twin.drain_notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].payload, b"ACK");

    twin.inject_disconnect();
    assert_eq!(twin.write_ff02(b"a"), Err(TwinError::Disconnected));
    Ok(())
}

#[test]
fn fsc_uart_dynamic_att_mtu_and_legacy_combined_layout() -> Result<(), TwinError> {
    let mut split = FscUartTwin::new(FscLayout::SplitTxRx);
    assert_eq!(split.service_uuid(), FSC_SERVICE_UUID);
    assert_eq!(split.write_uuid(), FSC_WRITE_UUID);
    assert_eq!(split.notify_uuid(), FSC_NOTIFY_UUID);
    assert_eq!(split.max_write_payload(), 20);
    split.write_cccd(FSC_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    split.set_echo_enabled(true);

    // 23 -> 247 -> 517 MTU progression
    assert_eq!(
        split.write_characteristic(FSC_WRITE_UUID, &[0xAB; 21]),
        Err(TwinError::PacketTooBig { len: 21, max: 20 })
    );
    split.write_characteristic(FSC_WRITE_UUID, &[0x01; 20])?;

    assert_eq!(split.negotiate_att_mtu(247)?, 244);
    assert_eq!(
        split.write_characteristic(FSC_WRITE_UUID, &[0x02; 245]),
        Err(TwinError::PacketTooBig { len: 245, max: 244 })
    );
    split.write_characteristic(FSC_WRITE_UUID, &[0x02; 244])?;

    assert_eq!(split.negotiate_att_mtu(517)?, 514);
    split.write_characteristic(FSC_WRITE_UUID, &[0x03; 514])?;
    assert_eq!(split.mtu_history(), &[23, 247, 517]);
    assert_eq!(split.received_payload().len(), 20 + 244 + 514);
    let echoed: Vec<u8> = split
        .drain_notifications()
        .into_iter()
        .flat_map(|n| n.payload)
        .collect();
    assert_eq!(echoed, split.received_payload());

    let mut legacy = FscUartTwin::new(FscLayout::LegacyCombined);
    assert_eq!(legacy.characteristic_uuids(), vec![FSC_COMBINED_UUID]);
    legacy.write_cccd(FSC_COMBINED_UUID, CCCD_NOTIFY_ENABLE)?;
    legacy.write_characteristic(FSC_COMBINED_UUID, b"legacy-ok")?;
    assert_eq!(legacy.received_payload(), b"legacy-ok");

    legacy.inject_disconnect();
    assert_eq!(
        legacy.write_characteristic(FSC_COMBINED_UUID, b"x"),
        Err(TwinError::Disconnected)
    );
    Ok(())
}

#[test]
fn custom_flow_1000_wire_format_and_flow_gate_integration() -> Result<(), Box<dyn std::error::Error>>
{
    let twin = Arc::new(Mutex::new(CustomFlow1000Twin::new(2, 160)));
    {
        let guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(guard.profile_code(), BLE_PROFILE_CUSTOM);
        assert_eq!(guard.profile_code(), 1000);
        assert_eq!(guard.write_mode_code(), WRITE_MODE_CUSTOM_FLOW);
        assert_eq!(guard.write_mode_code(), WriteMode::CustomFlow as i32);
    }

    let gate = FlowGate::new(true, 0, None);
    gate.set_custom_flow(Some(CustomFlowConfig {
        initial_credits: 0,
        initial_mtu: None,
        controller: Arc::new(CustomFlow1000Controller),
    }));

    {
        let mut guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
        guard.write_cccd(CUSTOM_FLOW_CTRL_UUID, CCCD_NOTIFY_ENABLE)?;
        guard.write_cccd(CUSTOM_FLOW_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
        assert!(guard.cccd_order_valid());
        let initial = guard.drain_notifications();
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].payload, encode_custom_flow_frame(2, 160));
        assert_eq!(initial[0].payload, [0xAA, 2, 0x00, 0xA0]);
        gate.on_flow_frame(&initial[0].payload);
    }

    let driver = FnDriver {
        write_fn: {
            let twin = twin.clone();
            move |chunk: &[u8]| {
                twin.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .write_data(chunk)
            }
        },
    };

    for _ in 0..2 {
        let permit = gate.reserve(WriteMode::CustomFlow, NOW)?;
        assert_eq!(permit.peer_mtu(), Some(160));
        assert_eq!(permit.write_packet(&driver, &[0x77; 160])?, 160);
    }
    assert!(
        matches!(gate.reserve(WriteMode::CustomFlow, NOW), Err(e) if e.code() == ErrorCode::Timeout)
    );

    {
        let mut guard = twin.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(guard.write_data(&[0x77]), Err(TwinError::CreditExhausted));
        guard.inject_credit_stall(2);
        guard.advance_tick(3, Some(240))?;
        assert!(guard.drain_notifications().is_empty());
        guard.advance_tick(3, Some(240))?;
        let next = guard.drain_notifications();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].payload, [0xAA, 3, 0x00, 0xF0]);
        gate.on_flow_frame(&next[0].payload);
    }

    let permit = gate.reserve(WriteMode::CustomFlow, NOW)?;
    assert_eq!(permit.peer_mtu(), Some(240));
    assert_eq!(permit.write_packet(&driver, &[0x88; 240])?, 240);
    assert_eq!(
        twin.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .received_payload()
            .len(),
        560
    );
    Ok(())
}
