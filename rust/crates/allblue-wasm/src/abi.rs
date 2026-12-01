//! Flat C-ABI linear-memory exports for direct `WebAssembly.instantiate` hosts.
#![allow(unsafe_code)]

use crate::engine::WasmChannelEngine;
use crate::types::{
    WriteStep, ERR_INVALID_ARG, STEP_DONE, STEP_SEND_SLICE, STEP_WAIT_BACKPRESSURE,
    STEP_WAIT_CREDIT, WASM_ABI_VERSION,
};
use std::alloc::{alloc, dealloc, Layout};
use std::ptr::NonNull;
use std::slice;

/// Returns the linear-memory WASM ABI version (`1`).
#[no_mangle]
pub extern "C" fn allblue_wasm_abi_version() -> u32 {
    WASM_ABI_VERSION
}

/// Allocates `len` bytes in linear memory for host-to-WASM buffer transfers.
///
/// Returns a non-null dangling pointer when `len == 0`, or null on allocation failure.
#[no_mangle]
pub extern "C" fn allblue_wasm_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return NonNull::<u8>::dangling().as_ptr();
    }
    let Ok(layout) = Layout::from_size_align(len, 1) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `layout` has non-zero size and valid 1-byte alignment.
    unsafe { alloc(layout) }
}

/// Frees a buffer previously returned by [`allblue_wasm_alloc`].
///
/// # Safety
/// If `ptr` is non-null and `len > 0`, `(ptr, len)` must have been returned by
/// [`allblue_wasm_alloc`] and must not have been freed already.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let Ok(layout) = Layout::from_size_align(len, 1) else {
        return;
    };
    // SAFETY: Caller passes the exact live `(ptr, len)` obtained from `allblue_wasm_alloc`.
    unsafe { dealloc(ptr, layout) };
}

/// Allocates a new [`WasmChannelEngine`] and returns an opaque pointer.
#[no_mangle]
pub extern "C" fn allblue_wasm_engine_new(
    ring_capacity: usize,
    write_mode: i32,
) -> *mut WasmChannelEngine {
    Box::into_raw(Box::new(WasmChannelEngine::new(ring_capacity, write_mode)))
}

/// Destroys a [`WasmChannelEngine`] created by [`allblue_wasm_engine_new`]. Null-safe.
///
/// # Safety
/// If `engine` is non-null, it must be a live pointer returned by [`allblue_wasm_engine_new`]
/// that is not aliased and has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_engine_free(engine: *mut WasmChannelEngine) {
    if engine.is_null() {
        return;
    }
    // SAFETY: `engine` was allocated by `Box::into_raw` in `allblue_wasm_engine_new`
    // and is freed at most once.
    unsafe {
        drop(Box::from_raw(engine));
    }
}

/// Sets the override chunk size (`0` clears the override).
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_set_override_chunk_size(
    engine: *mut WasmChannelEngine,
    override_chunk_size: usize,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.set_override_chunk_size(override_chunk_size);
    }
}

/// Updates transport write readiness (`0` = false, non-zero = true).
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_set_write_ready(engine: *mut WasmChannelEngine, ready: u32) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.set_write_ready(ready != 0);
    }
}

/// Updates the transport-negotiated maximum packet size in bytes.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_set_max_packet_size(
    engine: *mut WasmChannelEngine,
    max_packet_size: usize,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.set_max_packet_size(max_packet_size);
    }
}

/// Transitions the engine to `Disconnected`.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_set_disconnected(engine: *mut WasmChannelEngine) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.set_disconnected();
    }
}

/// Returns the current connection state (`0..=3`), or [`ERR_INVALID_ARG`] if `engine` is null.
///
/// # Safety
/// If `engine` is non-null, it must point to a live [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_state(engine: *const WasmChannelEngine) -> i32 {
    // SAFETY: Caller guarantees `engine` is null or a live shared reference.
    unsafe { engine_ref(engine) }.map_or(ERR_INVALID_ARG, |engine| engine.state() as i32)
}

/// Broadcasts inbound transport bytes to Track B and all open Track A watchers.
///
/// # Safety
/// `engine` must be null or a live, exclusively accessed [`WasmChannelEngine`].
/// If `len > 0`, `ptr` must be valid for reads of `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_push_inbound_data(
    engine: *mut WasmChannelEngine,
    ptr: *const u8,
    len: usize,
) {
    // SAFETY: Caller guarantees `engine` and `[ptr, ptr + len)` are valid for this call.
    let Some(engine) = (unsafe { engine_mut(engine) }) else {
        return;
    };
    // SAFETY: Caller guarantees `[ptr, ptr + len)` is readable when `len > 0`.
    let Some(bytes) = (unsafe { input_slice(ptr, len) }) else {
        return;
    };
    engine.push_inbound_data(bytes);
}

/// Feeds an inbound flow-control frame to the engine's IVT FF03 ledger.
///
/// # Safety
/// `engine` must be null or a live, exclusively accessed [`WasmChannelEngine`].
/// If `len > 0`, `ptr` must be valid for reads of `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_push_flow_control(
    engine: *mut WasmChannelEngine,
    ptr: *const u8,
    len: usize,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    let Some(engine) = (unsafe { engine_mut(engine) }) else {
        return;
    };
    // SAFETY: Caller guarantees `[ptr, ptr + len)` is readable when `len > 0`.
    let Some(bytes) = (unsafe { input_slice(ptr, len) }) else {
        return;
    };
    engine.push_flow_control(bytes);
}

/// Configures the `CustomFlow` (`1000`) ledger with initial credits and MTU.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_configure_custom_flow(
    engine: *mut WasmChannelEngine,
    initial_credits: u32,
    initial_mtu: u32,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.configure_custom_flow(initial_credits, initial_mtu);
    }
}

/// Uninstalls the active `CustomFlow` ledger.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_clear_custom_flow(engine: *mut WasmChannelEngine) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.clear_custom_flow();
    }
}

/// Applies a host-parsed `(credit_delta, new_mtu)` update to the `CustomFlow` ledger.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_apply_custom_flow_delta(
    engine: *mut WasmChannelEngine,
    credit_delta: i32,
    new_mtu: i32,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.apply_custom_flow_delta(credit_delta, new_mtu);
    }
}

/// Plans the next write slice.
///
/// Returns `0` (`Done`), `1` (`SendSlice`, writing `out_start` and `out_end`),
/// `2` (`WaitBackpressure`), `3` (`WaitCredit`), or a negative `allblue_status_t` error code.
///
/// # Safety
/// `engine`, `out_start`, and `out_end` must each be null or valid, properly aligned,
/// exclusively accessible pointers for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_plan_next_write_slice(
    engine: *mut WasmChannelEngine,
    total_payload_len: usize,
    current_offset: usize,
    mode_override: i32,
    out_start: *mut usize,
    out_end: *mut usize,
) -> i32 {
    if out_start.is_null() || out_end.is_null() {
        return ERR_INVALID_ARG;
    }
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    let Some(engine) = (unsafe { engine_mut(engine) }) else {
        return ERR_INVALID_ARG;
    };
    match engine.plan_next_write_slice(total_payload_len, current_offset, mode_override) {
        WriteStep::Done => STEP_DONE,
        WriteStep::SendSlice { start, end } => {
            // SAFETY: Both pointers were verified non-null and are caller-owned output slots.
            unsafe {
                *out_start = start;
                *out_end = end;
            }
            STEP_SEND_SLICE
        }
        WriteStep::WaitBackpressure => STEP_WAIT_BACKPRESSURE,
        WriteStep::WaitCredit => STEP_WAIT_CREDIT,
        WriteStep::Error(code) => code,
    }
}

/// Marks the most recently planned credit-gated slice as transmitted.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_consume_write_slice(engine: *mut WasmChannelEngine) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.consume_write_slice();
    }
}

/// Refunds the credit reserved by the last unconsumed slice (`1` = refunded, `0` = no-op).
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_refund_write_credit(engine: *mut WasmChannelEngine) -> u32 {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    unsafe { engine_mut(engine) }.map_or(0, |engine| u32::from(engine.refund_write_credit()))
}

/// Drains up to `out_cap` bytes from Track B into `out_ptr`.
///
/// # Safety
/// `engine` must be null or a live, exclusively accessed [`WasmChannelEngine`].
/// If `out_cap > 0`, `out_ptr` must be valid for writes of `out_cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_try_read(
    engine: *mut WasmChannelEngine,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    let Some(engine) = (unsafe { engine_mut(engine) }) else {
        return 0;
    };
    // SAFETY: Caller guarantees `[out_ptr, out_ptr + out_cap)` is writable when `out_cap > 0`.
    let Some(out) = (unsafe { output_slice(out_ptr, out_cap) }) else {
        return 0;
    };
    engine.try_read(out)
}

/// Clears buffered bytes from Track B without affecting Track A watchers.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_clear_read_buffer(engine: *mut WasmChannelEngine) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.clear_read_buffer();
    }
}

/// Returns unread bytes currently buffered in Track B.
///
/// # Safety
/// If `engine` is non-null, it must point to a live [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_buffered_len(engine: *const WasmChannelEngine) -> usize {
    // SAFETY: Caller guarantees `engine` is null or a live shared reference.
    unsafe { engine_ref(engine) }.map_or(0, WasmChannelEngine::buffered_len)
}

/// Returns cumulative bytes evicted from Track B by `DropOldest` overflow.
///
/// # Safety
/// If `engine` is non-null, it must point to a live [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_dropped_inbound_bytes(
    engine: *const WasmChannelEngine,
) -> u64 {
    // SAFETY: Caller guarantees `engine` is null or a live shared reference.
    unsafe { engine_ref(engine) }.map_or(0, WasmChannelEngine::dropped_inbound_bytes)
}

/// Opens an isolated Track A watcher (`0` = 64 KiB) and returns its ID (`0` on failure).
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_open_watcher(
    engine: *mut WasmChannelEngine,
    capacity: usize,
) -> u32 {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    unsafe { engine_mut(engine) }.map_or(0, |engine| engine.open_watcher(capacity))
}

/// Drains up to `out_cap` bytes from Track A watcher `watcher_id` into `out_ptr`.
///
/// # Safety
/// `engine` must be null or a live, exclusively accessed [`WasmChannelEngine`].
/// If `out_cap > 0`, `out_ptr` must be valid for writes of `out_cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_watcher_try_read(
    engine: *mut WasmChannelEngine,
    watcher_id: u32,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    let Some(engine) = (unsafe { engine_mut(engine) }) else {
        return 0;
    };
    // SAFETY: Caller guarantees `[out_ptr, out_ptr + out_cap)` is writable when `out_cap > 0`.
    let Some(out) = (unsafe { output_slice(out_ptr, out_cap) }) else {
        return 0;
    };
    engine.watcher_try_read(watcher_id, out)
}

/// Returns unread bytes currently buffered in Track A watcher `watcher_id`.
///
/// # Safety
/// If `engine` is non-null, it must point to a live [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_watcher_buffered_len(
    engine: *const WasmChannelEngine,
    watcher_id: u32,
) -> usize {
    // SAFETY: Caller guarantees `engine` is null or a live shared reference.
    unsafe { engine_ref(engine) }.map_or(0, |engine| engine.watcher_buffered_len(watcher_id))
}

/// Closes Track A watcher `watcher_id`.
///
/// # Safety
/// If `engine` is non-null, it must point to a live, exclusively accessed [`WasmChannelEngine`].
#[no_mangle]
pub unsafe extern "C" fn allblue_wasm_close_watcher(
    engine: *mut WasmChannelEngine,
    watcher_id: u32,
) {
    // SAFETY: Caller guarantees `engine` is null or exclusively borrowed and live.
    if let Some(engine) = unsafe { engine_mut(engine) } {
        engine.close_watcher(watcher_id);
    }
}

unsafe fn engine_ref<'a>(engine: *const WasmChannelEngine) -> Option<&'a WasmChannelEngine> {
    if engine.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees non-null `engine` points to a live engine for `'a`.
    Some(unsafe { &*engine })
}

unsafe fn engine_mut<'a>(engine: *mut WasmChannelEngine) -> Option<&'a mut WasmChannelEngine> {
    if engine.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees non-null `engine` is live and exclusively borrowed for `'a`.
    Some(unsafe { &mut *engine })
}

unsafe fn input_slice<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return None;
    }
    // SAFETY: Caller guarantees `[ptr, ptr + len)` is valid for reads for `'a`.
    Some(unsafe { slice::from_raw_parts(ptr, len) })
}

unsafe fn output_slice<'a>(ptr: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return None;
    }
    // SAFETY: Caller guarantees `[ptr, ptr + len)` is valid for exclusive writes for `'a`.
    Some(unsafe { slice::from_raw_parts_mut(ptr, len) })
}
