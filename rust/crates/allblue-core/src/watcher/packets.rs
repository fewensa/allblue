use super::{Event, Subscription, WatchHub};
use crate::Result;

/// Canonical 128-bit UUIDs identifying the GATT notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PacketSource {
    pub service_uuid: u128,
    pub characteristic_uuid: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketKind {
    #[default]
    Data,
    FlowControl,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PacketMetadata {
    pub source: Option<PacketSource>,
    pub kind: PacketKind,
    pub remote: Option<std::net::SocketAddr>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Packet {
    pub data: Vec<u8>,
    pub kind: PacketKind,
    pub remote_ip: Option<String>,
    pub remote_port: Option<u16>,
    pub source_address: Option<String>,
    pub source: Option<PacketSource>,
}

pub type PacketDetailCallback = Box<dyn Fn(&[u8], PacketMetadata) + Send + Sync>;
pub type PacketCallback = Box<dyn Fn(&[u8], Option<PacketSource>) + Send + Sync>;

/// Independent bounded FIFO of inbound packets, in arrival order.
pub struct PacketWatcher(pub(super) Subscription<Packet>);

impl PacketWatcher {
    pub fn close(&self) {
        self.0.close();
    }
    pub fn try_next(&self) -> Result<Option<Packet>> {
        self.0.queue.try_next()
    }
}

impl WatchHub {
    pub(crate) fn publish_packet(&self, data: &[u8], meta: PacketMetadata) {
        self.0.publish(Event::Data(data, meta));
    }

    pub(crate) fn watch_packets(&self) -> PacketWatcher {
        PacketWatcher(Subscription::new(
            self,
            0,
            None,
            self.0.reliable,
            |event| match event {
                Event::Data(data, meta) => Some(Packet {
                    data: data.to_vec(),
                    source: meta.source,
                    kind: meta.kind,
                    remote_ip: meta.remote.map(|addr| addr.ip().to_string()),
                    remote_port: meta.remote.map(|addr| addr.port()),
                    source_address: meta.remote.map(|addr| addr.to_string()),
                }),
                _ => None,
            },
        ))
    }

    pub(crate) fn watch_packet_details(&self, callback: PacketDetailCallback) -> Result<u64> {
        self.0.add(move |event| {
            if let Event::Data(data, meta) = event {
                callback(data, meta);
            }
        })
    }
}
