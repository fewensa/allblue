use allblue_wasm::{
    ConnectionState, FlowDelta, WasmChannelEngine, WriteMode, WriteStep, ERR_BUSY,
    ERR_DISCONNECTED, ERR_INTERNAL, ERR_INVALID_ARG, ERR_IO, ERR_NOT_FOUND, ERR_PACKET_TOO_BIG,
    ERR_PERMISSION, ERR_TIMEOUT, ERR_UNSUPPORTED, STATUS_OK,
};

#[test]
fn canonical_enum_and_status_values_match_rfc() {
    assert_eq!(
        [
            WriteMode::Default as i32,
            WriteMode::SinglePacket as i32,
            WriteMode::Chunked as i32,
            WriteMode::IvtFf03 as i32,
            WriteMode::CustomFlow as i32,
        ],
        [0, 1, 2, 3, 1000]
    );
    assert_eq!(
        [
            ConnectionState::Connecting as i32,
            ConnectionState::Connected as i32,
            ConnectionState::Disconnecting as i32,
            ConnectionState::Disconnected as i32,
        ],
        [0, 1, 2, 3]
    );
    assert_eq!(
        [
            STATUS_OK,
            ERR_INVALID_ARG,
            ERR_NOT_FOUND,
            ERR_PERMISSION,
            ERR_TIMEOUT,
            ERR_DISCONNECTED,
            ERR_PACKET_TOO_BIG,
            ERR_UNSUPPORTED,
            ERR_BUSY,
            ERR_IO,
            ERR_INTERNAL,
        ],
        [0, -1, -2, -3, -4, -5, -6, -7, -8, -9, -10]
    );
}

#[test]
fn single_packet_passthrough_backpressure_and_oversize_rejection() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::Chunked as i32);
    engine.set_max_packet_size(20);
    engine.set_override_chunk_size(4);

    // Oversize fails immediately with PacketTooBig even when backpressured.
    engine.set_write_ready(false);
    assert_eq!(
        engine.plan_next_write_slice(21, 0, WriteMode::SinglePacket as i32),
        WriteStep::Error(ERR_PACKET_TOO_BIG)
    );

    // Valid size stalls on backpressure until write_ready becomes true.
    assert_eq!(
        engine.plan_next_write_slice(20, 0, WriteMode::SinglePacket as i32),
        WriteStep::WaitBackpressure
    );
    engine.set_write_ready(true);

    // SinglePacket ignores override_chunk_size and sends the entire payload in one slice.
    assert_eq!(
        engine.plan_next_write_slice(20, 0, WriteMode::SinglePacket as i32),
        WriteStep::SendSlice { start: 0, end: 20 }
    );
    assert_eq!(
        engine.plan_next_write_slice(20, 20, WriteMode::SinglePacket as i32),
        WriteStep::Done
    );
    assert_eq!(
        engine.plan_next_write_slice(0, 0, WriteMode::SinglePacket as i32),
        WriteStep::Done
    );
}

#[test]
fn chunked_dynamic_mtu_override_and_backpressure_determinism() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::Default as i32);
    engine.set_max_packet_size(100);
    engine.set_override_chunk_size(40);

    let mut offset = 0usize;
    let total = 115usize;
    let mut slices = Vec::new();

    // First slice clamped by override_chunk_size (40).
    let step = engine.plan_next_write_slice(total, offset, WriteMode::Default as i32);
    assert_eq!(step, WriteStep::SendSlice { start: 0, end: 40 });
    slices.push((0, 40));
    offset = 40;

    // Backpressure pauses without advancing offset.
    engine.set_write_ready(false);
    assert_eq!(
        engine.plan_next_write_slice(total, offset, WriteMode::Chunked as i32),
        WriteStep::WaitBackpressure
    );
    engine.set_write_ready(true);

    // Clear override -> falls back to negotiated max_packet_size (100), then resize down to 50.
    engine.set_override_chunk_size(0);
    engine.set_max_packet_size(50);
    let step = engine.plan_next_write_slice(total, offset, WriteMode::Default as i32);
    assert_eq!(step, WriteStep::SendSlice { start: 40, end: 90 });
    slices.push((40, 90));
    offset = 90;

    // Final tail slice (25 bytes).
    let step = engine.plan_next_write_slice(total, offset, WriteMode::Default as i32);
    assert_eq!(
        step,
        WriteStep::SendSlice {
            start: 90,
            end: 115
        }
    );
    slices.push((90, 115));
    offset = 115;

    assert_eq!(
        engine.plan_next_write_slice(total, offset, WriteMode::Default as i32),
        WriteStep::Done
    );
    assert_eq!(slices, vec![(0, 40), (40, 90), (90, 115)]);
}

#[test]
fn ivt_ff03_credit_gating_dynamic_mtu_consume_and_refund() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::IvtFf03 as i32);
    engine.set_max_packet_size(512);

    // Starts with 0 credits -> WaitCredit.
    assert_eq!(
        engine.plan_next_write_slice(250, 0, WriteMode::Default as i32),
        WriteStep::WaitCredit
    );

    // Malformed / zero-MTU frames are safely ignored.
    engine.push_flow_control(&[]);
    engine.push_flow_control(&[0x01]);
    engine.push_flow_control(&[0x02, 0x00, 0x00]);
    engine.push_flow_control(&[0x02, 0x64]);
    engine.push_flow_control(&[0xFF, 0x05]);
    assert_eq!(engine.ivt_credits(), 0);

    // Valid MTU (100 = 0x0064 LE) and 2 credits.
    engine.push_flow_control(&[0x02, 0x64, 0x00]);
    engine.push_flow_control(&[0x01, 2]);
    assert_eq!(engine.ivt_credits(), 2);

    // Backpressure checked before consuming credit.
    engine.set_write_ready(false);
    assert_eq!(
        engine.plan_next_write_slice(250, 0, WriteMode::IvtFf03 as i32),
        WriteStep::WaitBackpressure
    );
    assert_eq!(engine.ivt_credits(), 2);
    engine.set_write_ready(true);

    // Plan slice 1 -> reserves 1 credit; simulate transport error and refund.
    assert_eq!(
        engine.plan_next_write_slice(250, 0, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice { start: 0, end: 100 }
    );
    assert_eq!(engine.ivt_credits(), 1);
    assert!(engine.refund_write_credit());
    assert_eq!(engine.ivt_credits(), 2);
    // Double refund must not fabricate credits.
    assert!(!engine.refund_write_credit());
    assert_eq!(engine.ivt_credits(), 2);

    // Retry slice 1 and explicitly commit with consume_write_slice.
    assert_eq!(
        engine.plan_next_write_slice(250, 0, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice { start: 0, end: 100 }
    );
    engine.consume_write_slice();
    assert!(!engine.refund_write_credit());
    assert_eq!(engine.ivt_credits(), 1);

    // Resize peer MTU dynamically to 120 bytes (0x0078 LE) before slice 2.
    engine.push_flow_control(&[0x02, 0x78, 0x00]);
    assert_eq!(
        engine.plan_next_write_slice(250, 100, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice {
            start: 100,
            end: 220
        }
    );
    assert_eq!(engine.ivt_credits(), 0);

    // Credits exhausted -> WaitCredit until replenished.
    assert_eq!(
        engine.plan_next_write_slice(250, 220, WriteMode::IvtFf03 as i32),
        WriteStep::WaitCredit
    );
    engine.push_flow_control(&[0x01, 1]);
    assert_eq!(
        engine.plan_next_write_slice(250, 220, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice {
            start: 220,
            end: 250
        }
    );
    assert_eq!(
        engine.plan_next_write_slice(250, 250, WriteMode::IvtFf03 as i32),
        WriteStep::Done
    );
}

#[test]
fn custom_flow_delta_hot_swap_generation_isolation_and_clear() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::CustomFlow as i32);
    engine.set_max_packet_size(256);

    // Unconfigured CustomFlow returns Unsupported (-7).
    assert_eq!(
        engine.plan_next_write_slice(64, 0, WriteMode::CustomFlow as i32),
        WriteStep::Error(ERR_UNSUPPORTED)
    );

    // Install CustomFlow with 1 initial credit and 40-byte peer MTU.
    engine.configure_custom_flow(1, 40);
    assert_eq!(engine.custom_credits(), Some(1));
    assert_eq!(
        engine.plan_next_write_slice(100, 0, WriteMode::CustomFlow as i32),
        WriteStep::SendSlice { start: 0, end: 40 }
    );
    assert_eq!(engine.custom_credits(), Some(0));

    // Hot-swap CustomFlow while slice is in flight: refund must NOT credit the new generation!
    engine.configure_custom_flow(0, 60);
    assert!(!engine.refund_write_credit());
    assert_eq!(engine.custom_credits(), Some(0));
    assert_eq!(
        engine.plan_next_write_slice(100, 40, WriteMode::CustomFlow as i32),
        WriteStep::WaitCredit
    );

    // Apply positive delta with unchanged MTU (new_mtu <= 0), then negative saturating delta.
    engine.apply_custom_flow_delta(2, 0);
    assert_eq!(engine.custom_credits(), Some(2));
    engine.apply_custom_flow_delta(-5, -1);
    assert_eq!(engine.custom_credits(), Some(0));

    // Grant 2 credits and update MTU to 30 bytes.
    engine.apply_custom_flow_delta(2, 30);
    assert_eq!(
        engine.plan_next_write_slice(100, 40, WriteMode::CustomFlow as i32),
        WriteStep::SendSlice { start: 40, end: 70 }
    );
    assert_eq!(
        engine.plan_next_write_slice(100, 70, WriteMode::CustomFlow as i32),
        WriteStep::SendSlice {
            start: 70,
            end: 100
        }
    );
    assert_eq!(
        engine.plan_next_write_slice(100, 100, WriteMode::CustomFlow as i32),
        WriteStep::Done
    );

    // Clearing custom flow reverts to Unsupported.
    engine.clear_custom_flow();
    assert_eq!(engine.custom_credits(), None);
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::CustomFlow as i32),
        WriteStep::Error(ERR_UNSUPPORTED)
    );
}

#[test]
fn chunked_default_retains_early_ivt_and_custom_flow_frames_independently() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::Chunked as i32);
    engine.set_max_packet_size(185);
    engine.configure_custom_flow_with_parser(0, 0, |pkt| match pkt {
        [0xAA, delta, hi, lo] => FlowDelta {
            credit_delta: i32::from(*delta as i8),
            new_mtu: i32::from(u16::from_be_bytes([*hi, *lo])),
        },
        _ => FlowDelta::default(),
    });

    // Early flow frames arrive while default mode is Chunked.
    engine.push_flow_control(&[0x02, 2, 0]);
    engine.push_flow_control(&[0x01, 2]);
    engine.push_flow_control(&[0xAA, 2, 0, 3]);

    // Chunked write succeeds without touching IVT or CustomFlow credits.
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::Default as i32),
        WriteStep::SendSlice { start: 0, end: 10 }
    );
    assert_eq!(engine.ivt_credits(), 2);
    assert_eq!(engine.custom_credits(), Some(2));

    // Overlapping frame [0x01, 2] updates IVT; custom parser ignores it.
    // Per-call IVT write uses the preserved 2-byte MTU and 2 credits.
    assert_eq!(
        engine.plan_next_write_slice(4, 0, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice { start: 0, end: 2 }
    );
    assert_eq!(
        engine.plan_next_write_slice(4, 2, WriteMode::IvtFf03 as i32),
        WriteStep::SendSlice { start: 2, end: 4 }
    );
    assert_eq!(engine.ivt_credits(), 0);
    assert_eq!(engine.custom_credits(), Some(2));

    // Per-call CustomFlow write uses the preserved 3-byte MTU and 2 credits.
    assert_eq!(
        engine.plan_next_write_slice(6, 0, WriteMode::CustomFlow as i32),
        WriteStep::SendSlice { start: 0, end: 3 }
    );
    assert_eq!(
        engine.plan_next_write_slice(6, 3, WriteMode::CustomFlow as i32),
        WriteStep::SendSlice { start: 3, end: 6 }
    );
    assert_eq!(engine.custom_credits(), Some(0));
}

#[test]
fn invalid_modes_offsets_and_zero_mtu_return_invalid_arg() {
    let mut engine = WasmChannelEngine::new(0, 999);
    engine.set_max_packet_size(64);

    // Invalid configured mode fails on Default override, while valid explicit override works.
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::Default as i32),
        WriteStep::Error(ERR_INVALID_ARG)
    );
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::Chunked as i32),
        WriteStep::SendSlice { start: 0, end: 10 }
    );
    // Unknown override fails.
    assert_eq!(
        engine.plan_next_write_slice(10, 0, 42),
        WriteStep::Error(ERR_INVALID_ARG)
    );
    // Offset past total length fails.
    assert_eq!(
        engine.plan_next_write_slice(10, 11, WriteMode::Chunked as i32),
        WriteStep::Error(ERR_INVALID_ARG)
    );

    // Zero max_packet_size rejects non-empty chunked/flow writes without deducting credits.
    engine.set_max_packet_size(0);
    engine.push_flow_control(&[0x01, 1]);
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::Chunked as i32),
        WriteStep::Error(ERR_INVALID_ARG)
    );
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::IvtFf03 as i32),
        WriteStep::Error(ERR_INVALID_ARG)
    );
    assert_eq!(engine.ivt_credits(), 1);
}
