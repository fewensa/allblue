use super::{Event, Subscription, WatchHub};
use crate::Result;

/// Canonical 128-bit UUIDs identifying the GATT notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PacketSource {
    pub service_uuid: u128,
    pub characteristic_uuid: u128,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Packet {
    pub data: Vec<u8>,
    pub source: Option<PacketSource>,
}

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
    pub(crate) fn push_packet(&self, data: &[u8], source: Option<PacketSource>) {
        self.0.publish(Event::Data(data, source, false));
    }

    pub(crate) fn push_flow_packet(&self, data: &[u8], source: PacketSource) {
        self.0.publish(Event::Data(data, Some(source), true));
    }

    pub(crate) fn watch_packets(&self) -> PacketWatcher {
        PacketWatcher(Subscription::new(self, 0, None, |event| match event {
            Event::Data(data, source, _) => Some(Packet {
                data: data.to_vec(),
                source,
            }),
            _ => None,
        }))
    }

    pub(crate) fn watch_packets_with_callback(&self, callback: PacketCallback) -> Result<u64> {
        self.0.add(move |event| {
            if let Event::Data(data, source, _) = event {
                callback(data, source);
            }
        })
    }
}
