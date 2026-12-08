use super::{lock, Event, Subscription, WatchHub, WatcherOptions};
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
pub struct PacketWatcher(pub(super) Subscription<Frame>);

pub(super) struct Frame {
    pub(super) completion: Option<std::sync::Arc<super::batch::Ticket>>,
    pub(super) bytes: Vec<u8>,
    pub(super) offset: usize,
    pub(super) meta: PacketMetadata,
}

impl Frame {
    pub(super) fn new(bytes: &[u8], meta: PacketMetadata) -> Self {
        Self {
            completion: None,
            bytes: bytes.to_vec(),
            offset: 0,
            meta,
        }
    }

    pub(super) fn into_bytes(mut self) -> Vec<u8> {
        self.bytes.drain(..self.offset);
        self.bytes
    }

    pub(super) fn into_packet(self) -> Packet {
        let meta = self.meta;
        Packet {
            data: self.bytes,
            source: meta.source,
            kind: meta.kind,
            remote_ip: meta.remote.map(|addr| addr.ip().to_string()),
            remote_port: meta.remote.map(|addr| addr.port()),
            source_address: meta.remote.map(|addr| addr.to_string()),
        }
    }
}

impl PacketWatcher {
    pub fn dropped(&self) -> u64 {
        lock(&self.0.queue.items).dropped
    }

    pub fn close(&self) {
        self.0.close();
    }
    pub fn try_next(&self) -> Result<Option<Packet>> {
        self.0.queue.try_next().map(|p| p.map(Frame::into_packet))
    }
}

impl WatchHub {
    pub(crate) fn publish_packet(&self, data: &[u8], meta: PacketMetadata) {
        self.0.publish(Event::Data(data, meta));
    }

    pub fn watch_packets(&self) -> PacketWatcher {
        self.watch_packets_with_options(WatcherOptions::default())
    }

    pub fn watch_packets_with_options(&self, options: WatcherOptions) -> PacketWatcher {
        PacketWatcher(Subscription::new(
            self,
            options,
            None,
            |event| match event {
                Event::Data(data, meta) => Some(Frame::new(data, meta)),
                _ => None,
            },
        ))
    }

    pub(crate) fn watch_packet_details(
        &self,
        callback: PacketDetailCallback,
        complete: Option<super::Doorbell>,
    ) -> Result<u64> {
        self.callback_subscription(callback, complete)
    }
}
