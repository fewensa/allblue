use std::sync::atomic::{AtomicU8, Ordering};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    Connecting = 0,
    Connected = 1,
    Disconnecting = 2,
    Disconnected = 3,
}

/// Stable cause of a returned channel's first terminal transition.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisconnectKind {
    LocalClose = 1,
    DeviceRemoved = 2,
    BluetoothLinkLost = 3,
    NetworkLost = 4,
    PeerClosed = 5,
    TransportError = 6,
    Unknown = 7,
}

#[derive(Debug, Clone)]
pub struct DisconnectReason {
    pub kind: DisconnectKind,
    pub error: Option<crate::Error>,
}

impl DisconnectReason {
    pub fn new(kind: DisconnectKind) -> Self {
        Self { kind, error: None }
    }

    pub(crate) fn from_error(error: crate::Error) -> Self {
        let kind = if error.code() == crate::ErrorCode::Disconnected {
            DisconnectKind::Unknown
        } else {
            DisconnectKind::TransportError
        };
        Self::new(kind).with_error(error)
    }

    pub fn with_error(mut self, error: crate::Error) -> Self {
        self.error = Some(error);
        self
    }
}

/// State of one connection. A new connection gets its own cell.
#[derive(Debug)]
pub struct AtomicStateCell(AtomicU8);

impl AtomicStateCell {
    pub const fn new(initial: ConnectionState) -> Self {
        Self(AtomicU8::new(initial as u8))
    }

    pub fn load(&self) -> ConnectionState {
        match self.0.load(Ordering::Acquire) {
            0 => ConnectionState::Connecting,
            1 => ConnectionState::Connected,
            2 => ConnectionState::Disconnecting,
            _ => ConnectionState::Disconnected,
        }
    }

    /// Returns true only for the caller that advanced the state.
    pub fn transition(&self, next: ConnectionState) -> bool {
        self.0.fetch_max(next as u8, Ordering::AcqRel) < next as u8
    }
}
