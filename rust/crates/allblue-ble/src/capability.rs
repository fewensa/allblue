use crate::{BleChannelDriver, BleObserver, ResolvedProfile, Uuid};
use allblue_core::{Channel, ConnectionState, Error, ErrorCode, RawDriver, Result};
use std::time::Duration;

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BleAdapterState {
    Unknown,
    On,
    Off,
    Unauthorized,
    Unsupported,
}
pub fn adapter_state() -> Result<BleAdapterState> {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    ))]
    {
        use crate::BleBackend;
        crate::backend::default_backend().adapter_state()
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    )))]
    {
        Ok(BleAdapterState::Unsupported)
    }
}
pub fn watch_adapter_state() -> Result<BleObserver<BleAdapterState>> {
    BleObserver::new(Duration::from_millis(500), adapter_state)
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
        channel
            .driver_as::<BleChannelDriver>()
            .map(|_| Self(channel.clone()))
    }
    fn driver(&self) -> Result<&BleChannelDriver> {
        if self.0.state() != ConnectionState::Connected {
            return Err(Error::disconnected());
        }
        self.0
            .driver_as()
            .ok_or_else(|| Error::new(ErrorCode::Unsupported, "Expected BLE channel"))
    }
    pub fn profile_info(&self) -> Result<ResolvedProfile> {
        Ok(self.driver()?.profile().clone())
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
        let driver = self.driver()?;
        let (att_mtu, max_write_payload) = driver.observed_limits();
        let (peer_limit, chunk_limit) = self.0.write_limits();
        Ok(BleMtu {
            att_mtu,
            max_write_payload,
            peer_limit,
            effective_payload: driver
                .max_packet_size()
                .min(chunk_limit.unwrap_or(usize::MAX))
                .min(
                    if driver.profile().write_mode == allblue_core::WriteMode::IvtFf03 {
                        peer_limit.unwrap_or(usize::MAX)
                    } else {
                        usize::MAX
                    },
                ),
        })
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
