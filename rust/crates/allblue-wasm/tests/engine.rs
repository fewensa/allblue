use allblue_wasm::{
    ConnectionState, WasmChannelEngine, WriteMode, WriteStep, DEFAULT_RING_CAPACITY,
    ERR_DISCONNECTED,
};

#[test]
fn broadcast_tee_non_interference_and_clear_isolation() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::Chunked as i32);
    assert_eq!(engine.state(), ConnectionState::Connected);

    let watcher_a = engine.open_watcher(0);
    let watcher_b = engine.open_watcher(16);
    assert_ne!(watcher_a, 0);
    assert_ne!(watcher_b, 0);
    assert_ne!(watcher_a, watcher_b);
    assert_eq!(engine.active_watchers(), 2);

    engine.push_inbound_data(b"stale-");
    assert_eq!(engine.buffered_len(), 6);
    assert_eq!(engine.buffered_bytes(), 6);
    assert_eq!(engine.watcher_buffered_len(watcher_a), 6);
    assert_eq!(engine.watcher_buffered_len(watcher_b), 6);

    // Clearing Track B must not discard any bytes buffered for Track A watchers.
    engine.clear_read_buffer();
    assert_eq!(engine.buffered_len(), 0);
    assert_eq!(engine.watcher_buffered_len(watcher_a), 6);
    assert_eq!(engine.watcher_buffered_len(watcher_b), 6);

    engine.push_inbound_data(b"fresh!");
    assert_eq!(engine.buffered_len(), 6);
    assert_eq!(engine.watcher_buffered_len(watcher_a), 12);
    assert_eq!(engine.watcher_buffered_len(watcher_b), 12);

    // Draining watcher A must not steal from Track B or watcher B.
    let mut buf = [0u8; 32];
    let n_a = engine.watcher_try_read(watcher_a, &mut buf);
    assert_eq!(&buf[..n_a], b"stale-fresh!");
    assert_eq!(engine.buffered_len(), 6);
    assert_eq!(engine.watcher_buffered_len(watcher_b), 12);

    // Draining Track B yields only post-clear bytes and leaves watcher B untouched.
    let n_track_b = engine.try_read(&mut buf);
    assert_eq!(&buf[..n_track_b], b"fresh!");
    assert_eq!(engine.buffered_len(), 0);
    assert_eq!(engine.watcher_buffered_len(watcher_b), 12);

    // Watcher B still reads the full stream including pre-clear bytes.
    let mut partial = [0u8; 5];
    assert_eq!(engine.watcher_try_read(watcher_b, &mut partial), 5);
    assert_eq!(&partial, b"stale");
    let rest = engine.watcher_try_read(watcher_b, &mut buf);
    assert_eq!(&buf[..rest], b"-fresh!");

    // Closing watcher A leaves watcher B receiving future broadcasts.
    engine.close_watcher(watcher_a);
    engine.close_watcher(watcher_a);
    assert_eq!(engine.active_watchers(), 1);

    engine.push_inbound_data(b"after");
    assert_eq!(engine.watcher_try_read(watcher_a, &mut buf), 0);
    let n_b2 = engine.watcher_try_read(watcher_b, &mut buf);
    assert_eq!(&buf[..n_b2], b"after");
    let n_track_b2 = engine.try_read(&mut buf);
    assert_eq!(&buf[..n_track_b2], b"after");
}

#[test]
fn drop_oldest_overflow_isolates_track_b_and_slow_watchers() {
    let mut engine = WasmChannelEngine::new(6, WriteMode::Default as i32);
    let fast_watcher = engine.open_watcher(32);
    let slow_watcher = engine.open_watcher(4);

    engine.push_inbound_data(b"1234");
    engine.push_inbound_data(b"5678");

    // Track B capacity is 6 -> dropped "12", retained "345678".
    assert_eq!(engine.dropped_inbound_bytes(), 2);
    assert_eq!(engine.buffered_len(), 6);
    // Slow watcher capacity is 4 -> dropped "1234", retained "5678".
    assert_eq!(engine.watcher_dropped_bytes(slow_watcher), 4);
    assert_eq!(engine.watcher_buffered_len(slow_watcher), 4);
    // Fast watcher capacity is 32 -> zero drops, retained all 8 bytes.
    assert_eq!(engine.watcher_dropped_bytes(fast_watcher), 0);
    assert_eq!(engine.watcher_buffered_len(fast_watcher), 8);

    // Push a single chunk larger than Track B capacity (10 bytes into cap 6).
    engine.push_inbound_data(b"abcdefghij");
    assert_eq!(engine.dropped_inbound_bytes(), 2 + 10);
    assert_eq!(engine.buffered_len(), 6);
    assert_eq!(engine.watcher_dropped_bytes(slow_watcher), 4 + 10);
    assert_eq!(engine.watcher_dropped_bytes(fast_watcher), 0);

    let mut out = [0u8; 32];
    let n_b = engine.try_read(&mut out);
    assert_eq!(&out[..n_b], b"efghij");
    let n_slow = engine.watcher_try_read(slow_watcher, &mut out);
    assert_eq!(&out[..n_slow], b"ghij");
    let n_fast = engine.watcher_try_read(fast_watcher, &mut out);
    assert_eq!(&out[..n_fast], b"12345678abcdefghij");

    // clear_read_buffer does not reset cumulative dropped count.
    engine.push_inbound_data(b"xyz");
    engine.clear_read_buffer();
    assert_eq!(engine.buffered_len(), 0);
    assert_eq!(engine.dropped_inbound_bytes(), 12);
}

#[test]
fn default_ring_capacity_is_64_kib_and_handles_wraparound_reads() {
    let mut engine = WasmChannelEngine::new(0, WriteMode::Default as i32);
    let block = vec![0xA5u8; DEFAULT_RING_CAPACITY];
    engine.push_inbound_data(&block);
    assert_eq!(engine.buffered_len(), DEFAULT_RING_CAPACITY);
    assert_eq!(engine.dropped_inbound_bytes(), 0);

    // Drain half, then push enough to wrap the VecDeque ring buffer cleanly.
    let mut half = vec![0u8; DEFAULT_RING_CAPACITY / 2];
    assert_eq!(engine.try_read(&mut half), DEFAULT_RING_CAPACITY / 2);
    assert!(half.iter().all(|&b| b == 0xA5));

    let extra = vec![0x5Au8; DEFAULT_RING_CAPACITY / 2 + 16];
    engine.push_inbound_data(&extra);
    assert_eq!(engine.buffered_len(), DEFAULT_RING_CAPACITY);
    assert_eq!(engine.dropped_inbound_bytes(), 16);

    let mut drained = vec![0u8; DEFAULT_RING_CAPACITY];
    assert_eq!(engine.try_read(&mut drained), DEFAULT_RING_CAPACITY);
    let first_segment = DEFAULT_RING_CAPACITY / 2 - 16;
    assert!(drained[..first_segment].iter().all(|&b| b == 0xA5));
    assert!(drained[first_segment..].iter().all(|&b| b == 0x5A));
}

#[test]
fn disconnect_drains_tail_bytes_and_rejects_new_operations() {
    let mut engine = WasmChannelEngine::new(64, WriteMode::Chunked as i32);
    let watcher = engine.open_watcher(64);
    engine.push_inbound_data(b"tail-data");
    engine.push_flow_control(&[0x01, 5]);
    engine.configure_custom_flow(2, 64);

    engine.set_disconnected();
    assert_eq!(engine.state(), ConnectionState::Disconnected);
    assert!(!engine.is_write_ready());

    // New inbound pushes, flow updates, readiness toggles, and watchers are ignored/rejected.
    engine.push_inbound_data(b"ignored");
    engine.push_flow_control(&[0x01, 10]);
    engine.apply_custom_flow_delta(10, 128);
    engine.set_write_ready(true);
    assert!(!engine.is_write_ready());
    assert_eq!(engine.ivt_credits(), 5);
    assert_eq!(engine.custom_credits(), Some(2));
    assert_eq!(engine.open_watcher(64), 0);
    assert!(!engine.refund_write_credit());

    // Any write slice planning returns Disconnected (-5), even for empty payloads.
    assert_eq!(
        engine.plan_next_write_slice(0, 0, WriteMode::Default as i32),
        WriteStep::Error(ERR_DISCONNECTED)
    );
    assert_eq!(
        engine.plan_next_write_slice(10, 0, WriteMode::SinglePacket as i32),
        WriteStep::Error(ERR_DISCONNECTED)
    );

    // Buffered tail bytes remain drainable from both Track B and Track A.
    let mut out = [0u8; 16];
    let n_b = engine.try_read(&mut out);
    assert_eq!(&out[..n_b], b"tail-data");
    assert_eq!(engine.try_read(&mut out), 0);

    let n_w = engine.watcher_try_read(watcher, &mut out);
    assert_eq!(&out[..n_w], b"tail-data");
    assert_eq!(engine.watcher_try_read(watcher, &mut out), 0);
}

#[test]
fn unknown_watcher_and_empty_inputs_are_safe_noops() {
    let mut engine = WasmChannelEngine::new(32, WriteMode::Default as i32);
    let mut buf = [0u8; 8];
    engine.push_inbound_data(&[]);
    assert_eq!(engine.buffered_len(), 0);
    assert_eq!(engine.try_read(&mut []), 0);
    assert_eq!(engine.watcher_try_read(0, &mut buf), 0);
    assert_eq!(engine.watcher_try_read(999, &mut buf), 0);
    assert_eq!(engine.watcher_buffered_len(999), 0);
    assert_eq!(engine.watcher_dropped_bytes(999), 0);
    engine.close_watcher(0);
    engine.close_watcher(999);
}
