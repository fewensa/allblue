use allblue_hwsim::twins::{
    FragmentationPattern, SppMode, SppRfcommTwin, TwinError, SPP_CUSTOM_VENDOR_UUID,
    SPP_STANDARD_UUID,
};

#[test]
fn spp_sdp_uuid_resolution_and_full_binary_echo() -> Result<(), TwinError> {
    let mut twin = SppRfcommTwin::new("ALLBlue-SPP", [0x10, 0x20, 0x30, 0x40, 0x50, 0x60], 4);
    assert_eq!(twin.rfcomm_channel(), 4);
    assert_eq!(
        twin.connect("0000dead-0000-1000-8000-00805f9b34fb"),
        Err(TwinError::InvalidUuid(
            "0000dead-0000-1000-8000-00805f9b34fb".to_string()
        ))
    );

    assert_eq!(twin.connect(SPP_STANDARD_UUID)?, 4);
    assert!(twin.is_connected());
    assert_eq!(twin.active_uuid(), Some(SPP_STANDARD_UUID));

    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    assert_eq!(twin.write_from_host(&all_bytes)?, 256);
    twin.set_fragmentation(FragmentationPattern::sequence(vec![1, 7, 13, 31]));

    let mut received = Vec::new();
    while received.len() < all_bytes.len() {
        let chunk = twin.read_to_host(64)?;
        assert!(!chunk.is_empty());
        received.extend_from_slice(&chunk);
    }
    assert_eq!(received, all_bytes);
    assert_eq!(twin.received_from_host(), all_bytes.as_slice());

    // Custom 128-bit UUID support
    let custom_uuid = "12345678-9abc-def0-1234-56789abcdef0";
    twin.add_sdp_uuid(custom_uuid);
    assert_eq!(twin.connect(SPP_CUSTOM_VENDOR_UUID)?, 4);
    assert_eq!(twin.connect(custom_uuid)?, 4);
    Ok(())
}

#[test]
fn spp_framed_command_reply_telemetry_and_disconnect_fault() -> Result<(), TwinError> {
    let mut twin = SppRfcommTwin::new("ALLBlue-SPP-Frame", [1, 2, 3, 4, 5, 6], 2);
    twin.connect(SPP_STANDARD_UUID)?;
    twin.set_mode(SppMode::FramedCommandReply { delimiter: b'\n' });
    twin.register_command_reply(b"PING\n".to_vec(), b"PONG\n".to_vec());

    // Unsolicited telemetry interleaved with partial command writes
    twin.push_unsolicited_telemetry(b"EVT:TEMP=42\n")?;
    twin.write_from_host(b"PI")?;
    assert_eq!(twin.read_to_host(64)?, b"EVT:TEMP=42\n");
    assert!(twin.read_to_host(64)?.is_empty());

    twin.write_from_host(b"NG\n")?;
    assert_eq!(twin.read_to_host(64)?, b"PONG\n");

    // Abrupt disconnect drains buffered bytes first, then signals Disconnected (POLLHUP)
    twin.push_unsolicited_telemetry(b"LAST")?;
    twin.inject_disconnect();
    assert_eq!(twin.write_from_host(b"MORE"), Err(TwinError::Disconnected));
    assert_eq!(twin.read_to_host(64)?, b"LAST");
    assert_eq!(twin.read_to_host(64), Err(TwinError::Disconnected));

    // Byte-threshold disconnect fault injection
    let mut fault_twin = SppRfcommTwin::new("ALLBlue-SPP-Drop", [6, 5, 4, 3, 2, 1], 1);
    fault_twin.connect(SPP_STANDARD_UUID)?;
    fault_twin.set_disconnect_after_tx_bytes(Some(10));
    assert_eq!(fault_twin.write_from_host(b"123456"), Ok(6));
    assert_eq!(
        fault_twin.write_from_host(b"789012"),
        Err(TwinError::Disconnected)
    );
    assert_eq!(fault_twin.received_from_host(), b"1234567890");
    assert!(!fault_twin.is_connected());
    Ok(())
}
