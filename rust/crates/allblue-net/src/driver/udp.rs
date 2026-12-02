use super::io::SocketIo;
use crate::{socket_sys, UdpEndpoint};
use allblue_core::{Channel, ChannelConfig, RawDriver, Result, Transport};
pub struct UdpChannelDriver {
    io: SocketIo,
    mtu: usize,
}
impl UdpChannelDriver {
    pub fn open(ep: UdpEndpoint, config: ChannelConfig) -> Result<Channel> {
        Channel::open_with(config, move |sink| {
            let (socket, dest) = socket_sys::udp(&ep).map_err(socket_sys::error)?;
            let mtu = usize::from(ep.max_datagram_size);
            let io = SocketIo::start(socket, sink, true, dest)?;
            Ok(Box::new(Self { io, mtu }))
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
    fn close(&self) -> Result<()> {
        self.io.close();
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
