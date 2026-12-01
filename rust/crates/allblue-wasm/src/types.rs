//! Canonical status codes, connection states, write modes, and planner steps.

/// Linear-memory WASM ABI version exported by `allblue-wasm`.
pub const WASM_ABI_VERSION: u32 = 1;

/// Default bounded ring capacity (64 KiB) for Track B and Track A queues.
pub const DEFAULT_RING_CAPACITY: usize = 64 * 1024;

/// Default BLE ATT payload size (ATT_MTU 23 - 3 header bytes) before negotiation.
pub const DEFAULT_MAX_PACKET_SIZE: usize = 20;

/// Canonical status codes aligned 1-to-1 with `allblue_status_t` and `allblue_core::ErrorCode`.
pub const STATUS_OK: i32 = 0;
pub const ERR_INVALID_ARG: i32 = -1;
pub const ERR_NOT_FOUND: i32 = -2;
pub const ERR_PERMISSION: i32 = -3;
pub const ERR_TIMEOUT: i32 = -4;
pub const ERR_DISCONNECTED: i32 = -5;
pub const ERR_PACKET_TOO_BIG: i32 = -6;
pub const ERR_UNSUPPORTED: i32 = -7;
pub const ERR_BUSY: i32 = -8;
pub const ERR_IO: i32 = -9;
pub const ERR_INTERNAL: i32 = -10;

/// Non-negative result tags returned by `allblue_wasm_plan_next_write_slice`.
pub const STEP_DONE: i32 = 0;
pub const STEP_SEND_SLICE: i32 = 1;
pub const STEP_WAIT_BACKPRESSURE: i32 = 2;
pub const STEP_WAIT_CREDIT: i32 = 3;

/// Connection lifecycle states aligned 1-to-1 with `allblue_conn_state_t`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    Connecting = 0,
    Connected = 1,
    Disconnecting = 2,
    Disconnected = 3,
}

impl ConnectionState {
    /// Returns true once disconnection has started or completed.
    pub const fn is_closing_or_closed(self) -> bool {
        matches!(self, Self::Disconnecting | Self::Disconnected)
    }
}

/// Unified pluggable write and flow-control modes aligned with `allblue_write_mode_t`.
///
/// Values `4..=999` are reserved for future built-in write protocols.
#[repr(i32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteMode {
    #[default]
    Default = 0,
    SinglePacket = 1,
    Chunked = 2,
    IvtFf03 = 3,
    CustomFlow = 1000,
}

impl WriteMode {
    /// Converts a raw ABI integer into a `WriteMode`.
    pub const fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Default),
            1 => Some(Self::SinglePacket),
            2 => Some(Self::Chunked),
            3 => Some(Self::IvtFf03),
            1000 => Some(Self::CustomFlow),
            _ => None,
        }
    }

    /// Resolves a per-call override against the channel's configured default mode.
    pub const fn resolve(self, configured: Self) -> Self {
        match (self, configured) {
            (Self::Default, Self::Default) => Self::Chunked,
            (Self::Default, mode) => mode,
            (mode, _) => mode,
        }
    }
}

/// Parsed credit and MTU adjustment produced by a custom flow-control parser.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FlowDelta {
    /// Signed credit adjustment applied with saturating arithmetic.
    pub credit_delta: i32,
    /// Positive values update the peer MTU; zero or negative values leave MTU unchanged.
    pub new_mtu: i32,
}

/// Synchronous, deterministic step produced by [`crate::WasmChannelEngine::plan_next_write_slice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStep {
    /// Host sends `payload[start..end]`, advances `current_offset = end`, and plans again.
    SendSlice { start: usize, end: usize },
    /// Host transport is backpressured (`write_ready == false`); await `set_write_ready(true)`.
    WaitBackpressure,
    /// Zero flow-control credits remain; await `push_flow_control` or `apply_custom_flow_delta`.
    WaitCredit,
    /// Entire `total_payload_len` has been sliced and dispatched.
    Done,
    /// Error code matching `allblue_status_t` (for example `-5` Disconnected, `-6` PacketTooBig).
    Error(i32),
}
