use crate::{
    discovery, ALLBlueDevice, ChannelConfig, CustomFlowConfig, DeviceFilter, DeviceWatcher,
    Endpoint, Result, StdIoBuilder, StdIoChannel, Transport,
};

/// Entry point for native channels, device snapshots, and live discovery.
pub struct ALLBlue;

impl ALLBlue {
    pub fn open(endpoint: impl Into<Endpoint>) -> Result<Channel> {
        Self::open_endpoint(endpoint.into(), None)
    }
    pub fn open_with_config(endpoint: impl Into<Endpoint>, cfg: ChannelConfig) -> Result<Channel> {
        Self::open_endpoint(endpoint.into(), Some(cfg))
    }
    fn open_endpoint(endpoint: Endpoint, config: Option<ChannelConfig>) -> Result<Channel> {
        let core = match endpoint {
            #[cfg(feature = "ble")]
            Endpoint::Ble(mut ep) => {
                if let Some(config) = config {
                    ep.channel = config;
                }
                crate::native::open_ble(ep)
            }
            #[cfg(feature = "classic")]
            Endpoint::Classic(mut ep) => {
                if let Some(config) = config {
                    ep.channel = config;
                }
                crate::native::open_classic(ep)
            }
            #[cfg(feature = "usb")]
            Endpoint::Usb(mut ep) => {
                if let Some(config) = config {
                    ep.channel = config;
                }
                crate::native::open_usb(ep)
            }
            #[cfg(feature = "serial")]
            Endpoint::Serial(mut ep) => {
                if let Some(config) = config {
                    ep.channel = config;
                }
                crate::native::open_serial(ep.0)
            }
            #[cfg(feature = "net")]
            Endpoint::Tcp(ep) => crate::net::TcpChannelDriver::open(ep, config.unwrap_or_default()),
            #[cfg(feature = "net")]
            Endpoint::Udp(ep) => crate::net::UdpChannelDriver::open(ep, config.unwrap_or_default()),
            Endpoint::Custom(factory) => {
                allblue_core::Channel::open_with(config.unwrap_or_default(), factory)
            }
        }?;
        Ok(Channel(core))
    }
    #[cfg(feature = "async")]
    pub fn open_async(endpoint: impl Into<Endpoint>) -> crate::OpenFuture {
        crate::async_channel::open(endpoint.into())
    }
    pub fn devices(
        transport: Transport,
        filter: Option<&dyn Fn(&ALLBlueDevice) -> bool>,
    ) -> Result<Vec<ALLBlueDevice>> {
        discovery::devices(transport, filter)
    }
    pub fn discover(
        transport: impl Into<crate::DiscoveryRequest>,
        filter: Option<DeviceFilter>,
    ) -> Result<DeviceWatcher> {
        discovery::request(transport.into(), filter)
    }
}

/// A shared channel. Each watcher receives a copy of the incoming data.
#[derive(Clone)]
pub struct Channel(pub(crate) allblue_core::Channel);

impl Channel {
    #[cfg(feature = "ble")]
    pub fn ble(&self) -> Option<allblue_ble::BleChannel> {
        allblue_ble::BleChannel::from_channel(&self.0)
    }
    pub fn state(&self) -> crate::ConnectionState {
        self.0.state()
    }
    pub fn terminal_error(&self) -> Option<crate::Error> {
        self.0.terminal_error()
    }
    pub fn disconnect_reason(&self) -> Option<crate::DisconnectReason> {
        self.0.disconnect_reason()
    }
    pub fn max_packet_size(&self) -> usize {
        self.0.max_packet_size()
    }
    pub fn driver_as<T: 'static>(&self) -> Option<&T> {
        self.0.driver_as::<T>()
    }
    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        self.0.try_read(buf)
    }
    pub fn watch_bytes(&self) -> crate::Watcher {
        self.watch()
    }
    pub fn watch_bytes_with_options(&self, options: crate::WatcherOptions) -> crate::Watcher {
        self.0.watch_bytes_with_options(options)
    }
    pub fn watch_packets_with_options(
        &self,
        options: crate::WatcherOptions,
    ) -> crate::PacketWatcher {
        self.0.watch_packets_with_options(options)
    }
    pub fn watch_packets(&self) -> crate::PacketWatcher {
        self.0.watch_packets()
    }
    pub fn watch(&self) -> crate::Watcher {
        self.0.watch()
    }
    pub fn watch_state(&self) -> crate::StateWatcher {
        self.0.watch_state()
    }

    pub fn read(&self, buf: &mut [u8], timeout: Option<std::time::Duration>) -> Result<usize> {
        self.0.read(buf, timeout)
    }
    pub fn read_exact(&self, buf: &mut [u8], timeout: std::time::Duration) -> Result<()> {
        self.0.read_exact(buf, timeout)
    }

    pub fn write(&self, data: &[u8], mode: crate::WriteMode) -> Result<()> {
        self.0.write(data, mode)
    }
    pub fn write_report(
        &self,
        data: &[u8],
        mode: crate::WriteMode,
        on_submitted: Option<&(dyn Fn() + Sync)>,
    ) -> crate::WriteReport {
        self.0.write_report_with(data, mode, on_submitted)
    }
    pub fn cancel_writes(&self) {
        self.0.cancel_writes()
    }

    pub fn close(&self) -> Result<()> {
        self.0.close()
    }

    pub fn stdio(&self) -> StdIoChannel {
        self.stdio_builder().build()
    }
    pub fn stdio_builder(&self) -> StdIoBuilder {
        StdIoBuilder::new(self.clone())
    }
    pub fn clear_read_buffer(&self) -> Result<()> {
        self.0.clear_read_buffer();
        Ok(())
    }
    pub fn set_custom_flow(&self, flow: impl Into<Option<CustomFlowConfig>>) -> Result<()> {
        self.0.set_custom_flow(flow.into())
    }
    #[cfg(feature = "async")]
    pub fn into_async(self) -> crate::AsyncChannel {
        crate::AsyncChannel::from(self)
    }
}
