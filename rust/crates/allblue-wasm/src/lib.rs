//! Deterministic zero-runtime browser engine for `ALLBlue`.

mod abi;
mod engine;
mod flow;
mod ring;
mod types;

pub use abi::{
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
};
pub use engine::WasmChannelEngine;
pub use types::{
    ConnectionState, FlowDelta, WriteMode, WriteStep, DEFAULT_MAX_PACKET_SIZE,
    DEFAULT_RING_CAPACITY, ERR_BUSY, ERR_DISCONNECTED, ERR_INTERNAL, ERR_INVALID_ARG, ERR_IO,
    ERR_NOT_FOUND, ERR_PACKET_TOO_BIG, ERR_PERMISSION, ERR_TIMEOUT, ERR_UNSUPPORTED, STATUS_OK,
    STEP_DONE, STEP_SEND_SLICE, STEP_WAIT_BACKPRESSURE, STEP_WAIT_CREDIT, WASM_ABI_VERSION,
};
