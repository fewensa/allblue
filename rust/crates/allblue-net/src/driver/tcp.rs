use super::io::SocketIo;
use crate::{socket_sys, TcpEndpoint};
use allblue_core::{Channel, ChannelConfig, RawDriver, Result, Transport};
/// Socket addresses observed immediately after connect, independent of the requested host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetInfo {
    pub local: Option<std::net::SocketAddr>,
    pub remote: Option<std::net::SocketAddr>,
}

pub struct TcpChannelDriver {
    info: NetInfo,
    io: SocketIo,
    mtu: usize,
}
impl TcpChannelDriver {
    pub fn open(ep: TcpEndpoint, config: ChannelConfig) -> Result<Channel> {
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
        mut ep: TcpEndpoint,
        config: ChannelConfig,
        interactive: bool,
        control: &allblue_core::OpenControl,
    ) -> Result<Channel> {
        let lease = super::prepare_hotspot(&mut ep.bind, ep.wifi.take(), interactive, control)?;
        control.run(true, move |budget| {
            let mut ep = ep.clone();
            if let Some(budget) = budget {
                ep.connect_timeout = ep.connect_timeout.min(budget);
            }
            Self::open_socket(ep, config.clone(), lease.clone())
        })
    }
    fn open_socket(
        ep: TcpEndpoint,
        mut config: ChannelConfig,
        lease: Option<std::sync::Arc<crate::HotspotLease>>,
    ) -> Result<Channel> {
        if config.overflow_policy == allblue_core::OverflowPolicy::TransportDefault {
            config.overflow_policy = ep.overflow_policy;
        }
        if let Some(cap) = ep.read_buffer_capacity {
            config.ring_capacity = cap;
        }
        Channel::open_stream_with(config, move |sink| {
            let socket = socket_sys::tcp(&ep).map_err(|e| {
                let retry = matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::TimedOut
                );
                let error = socket_sys::error(e);
                if retry {
                    error.with_transient_open()
                } else {
                    error
                }
            })?;
            let info = NetInfo {
                local: socket.local_addr().ok().and_then(|addr| addr.as_socket()),
                remote: socket.peer_addr().ok().and_then(|addr| addr.as_socket()),
            };
            let mtu = 16384;
            let io = SocketIo::start(socket, sink, false, None, lease)?;
            Ok(Box::new(Self { io, mtu, info }))
        })
    }
    /// The snapshot stays readable after close.
    pub fn net_info(&self) -> NetInfo {
        self.info
    }

    pub fn nodelay(&self) -> Result<bool> {
        self.io.socket()?.tcp_nodelay().map_err(socket_sys::error)
    }
}
impl RawDriver for TcpChannelDriver {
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
            datagram: false,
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
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
