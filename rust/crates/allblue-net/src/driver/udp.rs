use super::io::SocketIo;
use crate::{socket_sys, UdpEndpoint};
use allblue_core::{Channel, ChannelConfig, RawDriver, Result, Transport};
pub struct UdpChannelDriver {
    io: SocketIo,
    mtu: usize,
    #[cfg(target_os = "android")]
    multicast: std::sync::Mutex<Option<crate::hotspot::android::Locks>>,
}
impl UdpChannelDriver {
    pub fn open(ep: UdpEndpoint, config: ChannelConfig) -> Result<Channel> {
        if ep.wifi.is_some() {
            return Self::open_with_control(
                ep,
                config,
                false,
                &allblue_core::OpenControl::new(None)?,
            );
        }
        Self::open_socket(ep, config, None)
    }
    /// Prepare Wi-Fi once under the original open deadline, then retry only socket creation.
    pub fn open_with_control(
        mut ep: UdpEndpoint,
        config: ChannelConfig,
        interactive: bool,
        control: &allblue_core::OpenControl,
    ) -> Result<Channel> {
        let lease = super::prepare_hotspot(&mut ep.bind, ep.wifi.take(), interactive, control)?;
        control.run(true, move |_| {
            Self::open_socket(ep.clone(), config.clone(), lease.clone())
        })
    }
    fn open_socket(
        ep: UdpEndpoint,
        config: ChannelConfig,
        lease: Option<std::sync::Arc<crate::HotspotLease>>,
    ) -> Result<Channel> {
        Channel::open_with(config, move |sink| {
            // Group listeners do not necessarily have a send destination.
            // Own a reference before joining, so every early return releases it.
            #[cfg(target_os = "android")]
            let multicast = crate::hotspot::android::locks(ep.multicast_group.is_some())?;
            let (socket, dest) = socket_sys::udp(&ep).map_err(socket_sys::error)?;
            let mtu = usize::from(ep.max_datagram_size);
            let io = SocketIo::start(socket, sink, true, dest, lease)?;
            Ok(Box::new(Self {
                io,
                mtu,
                #[cfg(target_os = "android")]
                multicast: std::sync::Mutex::new(Some(multicast)),
            }))
        })
    }
}
impl RawDriver for UdpChannelDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Net)
    }
    fn max_packet_size(&self) -> usize {
        self.mtu
    }
    fn is_write_ready(&self) -> bool {
        self.io.ready()
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.io.write(packet)
    }
    fn write_capabilities(&self) -> allblue_core::WriteCapabilities {
        allblue_core::WriteCapabilities {
            confirmation: allblue_core::WriteConfirmation::OsAccepted,
            observes_submission: true,
            datagram: true,
        }
    }
    fn write_packet_tracked(
        &self,
        data: &[u8],
        cancellation: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.io.write_tracked(data, Some(cancellation), submitted)
    }
    fn close(&self) -> Result<()> {
        self.io.close();
        #[cfg(target_os = "android")]
        self.multicast
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
