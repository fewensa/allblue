//! Deterministic Broadcast-Tee channel engine for browser WebAssembly runtimes.

use crate::flow::FlowState;
use crate::ring::ByteRing;
use crate::types::{ConnectionState, FlowDelta, WriteStep};
use std::collections::BTreeMap;

/// Synchronous, zero-runtime Broadcast-Tee channel engine for Web Bluetooth,
/// WebUSB, and Web Serial SDKs.
///
/// Track B (`try_read` / `clear_read_buffer`) and every Track A watcher
/// (`open_watcher` / `watcher_try_read` / `close_watcher`) maintain completely
/// independent `DropOldest` byte rings so watchers never steal bytes from pull
/// reads and `clear_read_buffer` never affects active watchers.
pub struct WasmChannelEngine {
    state: ConnectionState,
    track_b: ByteRing,
    watchers: BTreeMap<u32, ByteRing>,
    next_watcher_id: u32,
    flow: FlowState,
}

impl WasmChannelEngine {
    /// Creates a connected engine with a Track-B `DropOldest` ring (`0` -> 64 KiB)
    /// and a default write mode (`0=Default/Chunked`, `1=SinglePacket`,
    /// `2=Chunked`, `3=IvtFf03`, `1000=CustomFlow`).
    pub fn new(ring_capacity: usize, write_mode: i32) -> Self {
        Self {
            state: ConnectionState::Connected,
            track_b: ByteRing::new(ring_capacity),
            watchers: BTreeMap::new(),
            next_watcher_id: 1,
            flow: FlowState::new(write_mode),
        }
    }

    /// Overrides the maximum chunk size for sliced writes (`0` clears the override).
    pub fn set_override_chunk_size(&mut self, override_chunk_size: usize) {
        self.flow.set_override_chunk_size(override_chunk_size);
    }

    /// Broadcasts inbound transport bytes to Track B and every open Track-A watcher.
    pub fn push_inbound_data(&mut self, bytes: &[u8]) {
        if self.state.is_closing_or_closed() || bytes.is_empty() {
            return;
        }
        self.track_b.push(bytes);
        for watcher in self.watchers.values_mut() {
            watcher.push(bytes);
        }
    }

    /// Feeds a flow-control frame to both the built-in IVT FF03 ledger and any
    /// installed custom flow parser, even when the default write mode is `Chunked`.
    pub fn push_flow_control(&mut self, bytes: &[u8]) {
        if self.state.is_closing_or_closed() {
            return;
        }
        self.flow.push_flow_control(bytes);
    }

    /// Installs or replaces the `CustomFlow` (`1000`) ledger with initial credits and MTU.
    pub fn configure_custom_flow(&mut self, initial_credits: u32, initial_mtu: u32) {
        if self.state.is_closing_or_closed() {
            return;
        }
        self.flow
            .configure_custom_flow(initial_credits, initial_mtu, None);
    }

    /// Installs or replaces the `CustomFlow` (`1000`) ledger together with a native parser
    /// invoked on every `push_flow_control` call.
    pub fn configure_custom_flow_with_parser(
        &mut self,
        initial_credits: u32,
        initial_mtu: u32,
        parser: impl Fn(&[u8]) -> FlowDelta + 'static,
    ) {
        if self.state.is_closing_or_closed() {
            return;
        }
        self.flow
            .configure_custom_flow(initial_credits, initial_mtu, Some(Box::new(parser)));
    }

    /// Uninstalls the active `CustomFlow` ledger.
    pub fn clear_custom_flow(&mut self) {
        self.flow.clear_custom_flow();
    }

    /// Applies a host-parsed `(credit_delta, new_mtu)` adjustment to the installed
    /// `CustomFlow` ledger.
    pub fn apply_custom_flow_delta(&mut self, credit_delta: i32, new_mtu: i32) {
        if self.state.is_closing_or_closed() {
            return;
        }
        self.flow.apply_custom_flow_delta(credit_delta, new_mtu);
    }

    /// Updates whether the host transport write queue can accept another packet.
    pub fn set_write_ready(&mut self, ready: bool) {
        if self.state.is_closing_or_closed() {
            return;
        }
        self.flow.set_write_ready(ready);
    }

    /// Returns whether the host transport is currently marked write-ready.
    pub fn is_write_ready(&self) -> bool {
        self.flow.is_write_ready()
    }

    /// Updates the transport-negotiated maximum packet size in bytes.
    pub fn set_max_packet_size(&mut self, max_packet_size: usize) {
        self.flow.set_max_packet_size(max_packet_size);
    }

    /// Returns the currently configured maximum packet size in bytes.
    pub fn max_packet_size(&self) -> usize {
        self.flow.max_packet_size()
    }

    /// Transitions the engine to `Disconnected`. Already-buffered Track B and Track A
    /// tail bytes remain drainable until empty.
    pub fn set_disconnected(&mut self) {
        self.state = ConnectionState::Disconnected;
        self.flow.disconnect();
    }

    /// Returns the current connection lifecycle state.
    pub fn state(&self) -> ConnectionState {
        self.state
    }

    /// Returns the current IVT FF03 credit balance.
    pub fn ivt_credits(&self) -> u32 {
        self.flow.ivt_credits()
    }

    /// Returns the current `CustomFlow` credit balance when installed.
    pub fn custom_credits(&self) -> Option<u32> {
        self.flow.custom_credits()
    }

    /// Computes the next deterministic write action for `payload[current_offset..total_payload_len]`.
    ///
    /// In credit-gated modes (`IvtFf03`, `CustomFlow`), returning [`WriteStep::SendSlice`]
    /// reserves one credit. Call [`Self::consume_write_slice`] after transmission succeeds,
    /// or [`Self::refund_write_credit`] if the host transport fails before sending.
    pub fn plan_next_write_slice(
        &mut self,
        total_payload_len: usize,
        current_offset: usize,
        mode_override: i32,
    ) -> WriteStep {
        self.flow.plan_next_write_slice(
            self.state.is_closing_or_closed(),
            total_payload_len,
            current_offset,
            mode_override,
        )
    }

    /// Marks the most recently planned credit-gated slice as transmitted so it cannot be refunded.
    pub fn consume_write_slice(&mut self) {
        self.flow.consume_write_slice();
    }

    /// Refunds the credit reserved by the most recently planned slice if it has not been
    /// consumed and the originating flow configuration is still active.
    pub fn refund_write_credit(&mut self) -> bool {
        if self.state.is_closing_or_closed() {
            return false;
        }
        self.flow.refund_write_credit()
    }

    /// Drains up to `out.len()` bytes from Track B without affecting Track A watchers.
    pub fn try_read(&mut self, out: &mut [u8]) -> usize {
        self.track_b.try_read(out)
    }

    /// Clears all buffered bytes from Track B without affecting any Track A watcher.
    pub fn clear_read_buffer(&mut self) {
        self.track_b.clear();
    }

    /// Returns the number of unread bytes currently buffered in Track B.
    pub fn buffered_len(&self) -> usize {
        self.track_b.len()
    }

    /// Alias for [`Self::buffered_len`] matching the RFC-0002 method name.
    pub fn buffered_bytes(&self) -> usize {
        self.buffered_len()
    }

    /// Returns the cumulative number of bytes evicted from Track B by `DropOldest` overflow.
    pub fn dropped_inbound_bytes(&self) -> u64 {
        self.track_b.dropped_bytes()
    }

    /// Opens an isolated Track-A watcher with `capacity` bytes (`0` -> 64 KiB) and
    /// returns its non-zero watcher ID, or `0` if disconnected or IDs are exhausted.
    pub fn open_watcher(&mut self, capacity: usize) -> u32 {
        if self.state.is_closing_or_closed() {
            return 0;
        }
        let Some(id) = self.allocate_watcher_id() else {
            return 0;
        };
        self.watchers.insert(id, ByteRing::new(capacity));
        id
    }

    /// Drains up to `out.len()` bytes from watcher `watcher_id` without affecting Track B
    /// or other watchers.
    pub fn watcher_try_read(&mut self, watcher_id: u32, out: &mut [u8]) -> usize {
        self.watchers
            .get_mut(&watcher_id)
            .map_or(0, |ring| ring.try_read(out))
    }

    /// Returns the number of unread bytes buffered in watcher `watcher_id`.
    pub fn watcher_buffered_len(&self, watcher_id: u32) -> usize {
        self.watchers.get(&watcher_id).map_or(0, ByteRing::len)
    }

    /// Returns the cumulative bytes evicted by overflow for watcher `watcher_id`.
    pub fn watcher_dropped_bytes(&self, watcher_id: u32) -> u64 {
        self.watchers
            .get(&watcher_id)
            .map_or(0, ByteRing::dropped_bytes)
    }

    /// Closes and removes Track-A watcher `watcher_id`.
    pub fn close_watcher(&mut self, watcher_id: u32) {
        self.watchers.remove(&watcher_id);
    }

    /// Returns the number of currently open Track-A watchers.
    pub fn active_watchers(&self) -> usize {
        self.watchers.len()
    }

    fn allocate_watcher_id(&mut self) -> Option<u32> {
        let start = self.next_watcher_id.max(1);
        let mut candidate = start;
        loop {
            if !self.watchers.contains_key(&candidate) {
                self.next_watcher_id = candidate.wrapping_add(1).max(1);
                return Some(candidate);
            }
            candidate = candidate.wrapping_add(1).max(1);
            if candidate == start {
                return None;
            }
        }
    }
}
