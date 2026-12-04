use crate::{
    BleObserver, Channel, ConnectionState, Error, ErrorCode, ResolvedProfile, Result, Uuid,
};
use std::time::Duration;

/// GATT operations on the connection attached to this channel. Providers must
/// permit concurrent calls and settle pending reads when their attachment ends.
pub trait RawBleCapability: Send + Sync {
    fn profile_info(&self) -> Result<ResolvedProfile>;
    fn read_value(
        &self,
        characteristic: Uuid,
        service: Option<Uuid>,
        timeout: Duration,
    ) -> Result<Vec<u8>>;
    /// Include the shared flow controller's peer limit when it governs this connection.
    fn mtu(&self, peer_limit: Option<usize>) -> Result<BleMtu>;
    fn supports_mtu_updates(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BleMtu {
    pub att_mtu: Option<usize>,
    pub max_write_payload: Option<usize>,
    pub peer_limit: Option<usize>,
    pub effective_payload: usize,
}

/// A capability sharing ownership and close state with its originating channel.
#[derive(Clone)]
pub struct BleChannel(Channel);
impl BleChannel {
    pub fn from_channel(channel: &Channel) -> Option<Self> {
        channel.ble_capability().map(|_| Self(channel.clone()))
    }
    fn driver(&self) -> Result<&dyn RawBleCapability> {
        if self.0.state() != ConnectionState::Connected {
            return Err(Error::disconnected());
        }
        self.0
            .ble_capability()
            .ok_or_else(|| Error::new(ErrorCode::Unsupported, "Expected BLE channel"))
    }
    pub fn profile_info(&self) -> Result<ResolvedProfile> {
        self.driver()?.profile_info()
    }
    pub fn read_characteristic(
        &self,
        characteristic: Uuid,
        service: Option<Uuid>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        self.driver()?.read_value(characteristic, service, timeout)
    }
    pub fn mtu(&self) -> Result<BleMtu> {
        let (peer_limit, chunk_limit) = self.0.write_limits();
        let mut snapshot = self.driver()?.mtu(peer_limit)?;
        if let Some(limit) = chunk_limit {
            snapshot.effective_payload = snapshot.effective_payload.min(limit);
        }
        Ok(snapshot)
    }
    pub fn watch_mtu(&self) -> Result<BleObserver<BleMtu>> {
        if !self.driver()?.supports_mtu_updates() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "MTU changes unavailable",
            ));
        }
        let channel = self.clone();
        BleObserver::new(Duration::from_millis(100), move || channel.mtu())
    }
}
