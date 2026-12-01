#![allow(unsafe_code)]

use allblue_wasm::{
    allblue_wasm_abi_version, allblue_wasm_alloc, allblue_wasm_apply_custom_flow_delta,
    allblue_wasm_buffered_len, allblue_wasm_clear_custom_flow, allblue_wasm_clear_read_buffer,
    allblue_wasm_close_watcher, allblue_wasm_configure_custom_flow,
    allblue_wasm_consume_write_slice, allblue_wasm_dealloc, allblue_wasm_dropped_inbound_bytes,
    allblue_wasm_engine_free, allblue_wasm_engine_new, allblue_wasm_open_watcher,
    allblue_wasm_plan_next_write_slice, allblue_wasm_push_flow_control,
    allblue_wasm_push_inbound_data, allblue_wasm_refund_write_credit,
    allblue_wasm_set_disconnected, allblue_wasm_set_max_packet_size,
    allblue_wasm_set_override_chunk_size, allblue_wasm_set_write_ready, allblue_wasm_state,
    allblue_wasm_try_read, allblue_wasm_watcher_buffered_len, allblue_wasm_watcher_try_read,
    ConnectionState, WriteMode, ERR_DISCONNECTED, ERR_INVALID_ARG, ERR_UNSUPPORTED, STEP_DONE,
    STEP_SEND_SLICE, STEP_WAIT_BACKPRESSURE, STEP_WAIT_CREDIT, WASM_ABI_VERSION,
};
use std::ptr;
use std::slice;

#[test]
fn flat_c_abi_roundtrip_broadcast_tee_and_slice_planner() {
    assert_eq!(allblue_wasm_abi_version(), WASM_ABI_VERSION);

    let engine = allblue_wasm_engine_new(8, WriteMode::Default as i32);
    assert!(!engine.is_null());

    // SAFETY: `engine`, linear-memory buffers, and stack out-slots remain live and
    // exclusively owned by this single-threaded test throughout the block.
    unsafe {
        assert_eq!(
            allblue_wasm_state(engine),
            ConnectionState::Connected as i32
        );

        let watcher = allblue_wasm_open_watcher(engine, 32);
        assert_ne!(watcher, 0);

        // Exercise linear-memory alloc/dealloc with inbound data push & read.
        let msg = b"hello-wasm";
        let in_ptr = allblue_wasm_alloc(msg.len());
        assert!(!in_ptr.is_null());
        ptr::copy_nonoverlapping(msg.as_ptr(), in_ptr, msg.len());
        allblue_wasm_push_inbound_data(engine, in_ptr, msg.len());
        allblue_wasm_dealloc(in_ptr, msg.len());

        // Track B cap is 8 -> dropped 2 bytes ("he"), buffered 8 ("llo-wasm").
        assert_eq!(allblue_wasm_dropped_inbound_bytes(engine), 2);
        assert_eq!(allblue_wasm_buffered_len(engine), 8);
        assert_eq!(allblue_wasm_watcher_buffered_len(engine, watcher), 10);

        // Clearing Track B leaves watcher intact.
        allblue_wasm_clear_read_buffer(engine);
        assert_eq!(allblue_wasm_buffered_len(engine), 0);
        assert_eq!(allblue_wasm_watcher_buffered_len(engine, watcher), 10);

        let out_ptr = allblue_wasm_alloc(16);
        assert!(!out_ptr.is_null());
        let n_w = allblue_wasm_watcher_try_read(engine, watcher, out_ptr, 16);
        assert_eq!(n_w, 10);
        let received = slice::from_raw_parts(out_ptr, n_w);
        assert_eq!(received, b"hello-wasm");
        assert_eq!(allblue_wasm_try_read(engine, out_ptr, 16), 0);
        allblue_wasm_dealloc(out_ptr, 16);

        // Exercise write-slice planning over C-ABI across Chunked, IVT FF03, and CustomFlow.
        allblue_wasm_set_max_packet_size(engine, 100);
        allblue_wasm_set_override_chunk_size(engine, 30);

        let mut start = 0usize;
        let mut end = 0usize;
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                50,
                0,
                WriteMode::Default as i32,
                &mut start,
                &mut end
            ),
            STEP_SEND_SLICE
        );
        assert_eq!((start, end), (0, 30));

        allblue_wasm_set_write_ready(engine, 0);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                50,
                30,
                WriteMode::Default as i32,
                &mut start,
                &mut end
            ),
            STEP_WAIT_BACKPRESSURE
        );
        allblue_wasm_set_write_ready(engine, 1);

        // IVT FF03 flow frame + refund + consume.
        let mtu_frame = [0x02u8, 25, 0];
        let credit_frame = [0x01u8, 1];
        allblue_wasm_push_flow_control(engine, mtu_frame.as_ptr(), mtu_frame.len());
        allblue_wasm_push_flow_control(engine, credit_frame.as_ptr(), credit_frame.len());

        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                50,
                0,
                WriteMode::IvtFf03 as i32,
                &mut start,
                &mut end
            ),
            STEP_SEND_SLICE
        );
        assert_eq!((start, end), (0, 25));
        assert_eq!(allblue_wasm_refund_write_credit(engine), 1);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                50,
                0,
                WriteMode::IvtFf03 as i32,
                &mut start,
                &mut end
            ),
            STEP_SEND_SLICE
        );
        allblue_wasm_consume_write_slice(engine);
        assert_eq!(allblue_wasm_refund_write_credit(engine), 0);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                50,
                25,
                WriteMode::IvtFf03 as i32,
                &mut start,
                &mut end
            ),
            STEP_WAIT_CREDIT
        );

        // CustomFlow configure, delta, plan, clear.
        allblue_wasm_configure_custom_flow(engine, 0, 20);
        allblue_wasm_apply_custom_flow_delta(engine, 1, 15);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                15,
                0,
                WriteMode::CustomFlow as i32,
                &mut start,
                &mut end
            ),
            STEP_SEND_SLICE
        );
        assert_eq!((start, end), (0, 15));
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                15,
                15,
                WriteMode::CustomFlow as i32,
                &mut start,
                &mut end
            ),
            STEP_DONE
        );
        allblue_wasm_clear_custom_flow(engine);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                15,
                0,
                WriteMode::CustomFlow as i32,
                &mut start,
                &mut end
            ),
            ERR_UNSUPPORTED
        );

        // Disconnect and clean up.
        allblue_wasm_set_disconnected(engine);
        assert_eq!(
            allblue_wasm_state(engine),
            ConnectionState::Disconnected as i32
        );
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                15,
                0,
                WriteMode::Default as i32,
                &mut start,
                &mut end
            ),
            ERR_DISCONNECTED
        );
        allblue_wasm_close_watcher(engine, watcher);
        allblue_wasm_engine_free(engine);
    }
}

#[test]
fn flat_c_abi_null_and_zero_len_guards() {
    let zero_ptr = allblue_wasm_alloc(0);
    assert!(!zero_ptr.is_null());

    // SAFETY: All ABI functions explicitly guard against null pointers and zero lengths.
    unsafe {
        allblue_wasm_dealloc(zero_ptr, 0);
        allblue_wasm_dealloc(ptr::null_mut(), 16);

        assert_eq!(allblue_wasm_state(ptr::null()), ERR_INVALID_ARG);
        assert_eq!(allblue_wasm_buffered_len(ptr::null()), 0);
        assert_eq!(allblue_wasm_dropped_inbound_bytes(ptr::null()), 0);
        assert_eq!(allblue_wasm_open_watcher(ptr::null_mut(), 16), 0);
        assert_eq!(
            allblue_wasm_try_read(ptr::null_mut(), ptr::null_mut(), 0),
            0
        );
        assert_eq!(
            allblue_wasm_watcher_try_read(ptr::null_mut(), 1, ptr::null_mut(), 0),
            0
        );
        assert_eq!(allblue_wasm_watcher_buffered_len(ptr::null(), 1), 0);
        assert_eq!(allblue_wasm_refund_write_credit(ptr::null_mut()), 0);
        allblue_wasm_push_inbound_data(ptr::null_mut(), ptr::null(), 0);
        allblue_wasm_push_flow_control(ptr::null_mut(), ptr::null(), 0);
        allblue_wasm_engine_free(ptr::null_mut());

        let mut start = 0usize;
        let mut end = 0usize;
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                ptr::null_mut(),
                10,
                0,
                WriteMode::Default as i32,
                &mut start,
                &mut end
            ),
            ERR_INVALID_ARG
        );

        let engine = allblue_wasm_engine_new(16, WriteMode::Default as i32);
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                10,
                0,
                WriteMode::Default as i32,
                ptr::null_mut(),
                &mut end
            ),
            ERR_INVALID_ARG
        );
        assert_eq!(
            allblue_wasm_plan_next_write_slice(
                engine,
                10,
                0,
                WriteMode::Default as i32,
                &mut start,
                ptr::null_mut()
            ),
            ERR_INVALID_ARG
        );
        allblue_wasm_engine_free(engine);
    }
}
