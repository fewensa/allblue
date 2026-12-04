use crate::{
    net::{NetInfo, TcpChannelDriver},
    Channel, Result,
};

impl Channel {
    /// Returns the connected TCP snapshot, including after close, or None for other channels.
    pub fn net_info(&self) -> Result<Option<NetInfo>> {
        Ok(self
            .driver_as::<TcpChannelDriver>()
            .map(TcpChannelDriver::net_info))
    }
}

#[cfg(feature = "async")]
impl crate::AsyncChannel {
    /// Returns the same socket snapshot as the synchronous channel without performing I/O.
    pub fn net_info(&self) -> Result<Option<NetInfo>> {
        Ok(self
            .driver_as::<TcpChannelDriver>()
            .map(TcpChannelDriver::net_info))
    }
}
