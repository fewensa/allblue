use crate::{
    Channel, ChannelConfig, InboundSink, RawDriver, Result, Transport, WriteCancellation,
    WriteCapabilities,
};
use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriverOwnership {
    #[default]
    Borrowed,
    Transferred,
}

/// An externally managed connection. Each attachment gets its own sink. On
/// detach, remove that sink and settle its pending work, including a partially
/// installed attachment. Use sink identity when an external driver is shared.
pub trait CustomDriver: RawDriver {
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()>;
    fn detach(&self, sink: &Arc<dyn InboundSink>);
}

pub struct CustomEndpoint {
    driver: Arc<dyn CustomDriver>,
    ownership: DriverOwnership,
}

impl CustomEndpoint {
    pub fn new(driver: Arc<dyn CustomDriver>) -> Self {
        Self {
            driver,
            ownership: DriverOwnership::Borrowed,
        }
    }

    pub fn with_ownership(mut self, ownership: DriverOwnership) -> Self {
        self.ownership = ownership;
        self
    }

    /// Ownership is accepted immediately before calling attach. Thereafter
    /// even a failed attach detaches and closes a transferred driver once.
    pub fn attach(self, sink: Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>> {
        let attachment = Attachment {
            driver: self.driver,
            ownership: self.ownership,
            sink,
            closed: AtomicBool::new(false),
        };
        attachment.driver.attach(attachment.sink.clone())?;
        Ok(Box::new(attachment))
    }
    pub fn open(self, config: ChannelConfig) -> Result<Channel> {
        Channel::open_with(config, |sink| self.attach(sink))
    }
}

struct Attachment {
    driver: Arc<dyn CustomDriver>,
    ownership: DriverOwnership,
    sink: Arc<dyn InboundSink>,
    closed: AtomicBool,
}

impl RawDriver for Attachment {
    fn transport(&self) -> Option<Transport> {
        self.driver.transport()
    }
    fn max_packet_size(&self) -> usize {
        self.driver.max_packet_size()
    }
    fn is_write_ready(&self) -> bool {
        self.driver.is_write_ready()
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.driver.write_packet(packet)
    }
    fn ble_capability(&self) -> Option<&dyn crate::RawBleCapability> {
        self.driver.ble_capability()
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        self.driver.write_capabilities()
    }
    fn write_packet_tracked(
        &self,
        packet: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.driver.write_packet_tracked(packet, cancel, submitted)
    }

    fn close(&self) -> Result<()> {
        if self.closed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        self.driver.detach(&self.sink);
        if self.ownership == DriverOwnership::Transferred {
            self.driver.close()?;
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self.driver.as_any()
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
