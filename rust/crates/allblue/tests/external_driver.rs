use allblue::{
    ALLBlue, ChannelConfig, CustomDriver, CustomEndpoint, DisconnectKind, DisconnectReason,
    DriverOwnership, Error, ErrorCode, InboundSink, RawDriver, Result, Transport,
    WriteCapabilities, WriteMode,
};
use std::any::Any;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex, PoisonError,
};
use std::time::Duration;

#[derive(Default)]
struct DatagramDriver {
    sink: Mutex<Option<Arc<dyn InboundSink>>>,
    detached: AtomicUsize,
    closed: AtomicUsize,
}

impl DatagramDriver {
    fn sink(&self) -> Result<Arc<dyn InboundSink>> {
        self.sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(Error::disconnected)
    }
}

impl RawDriver for DatagramDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Net)
    }
    fn max_packet_size(&self) -> usize {
        8
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        WriteCapabilities {
            datagram: true,
            ..Default::default()
        }
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.sink()?.push_datagram(
            packet,
            "127.0.0.1:1234"
                .parse()
                .map_err(|_| Error::disconnected())?,
        );
        Ok(packet.len())
    }
    fn close(&self) -> Result<()> {
        self.closed.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl CustomDriver for DatagramDriver {
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let mut current = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        if current.is_some() {
            return Err(Error::new(ErrorCode::Busy, "already attached"));
        }
        *current = Some(sink);
        Ok(())
    }
    fn detach(&self, old: &Arc<dyn InboundSink>) {
        self.detached.fetch_add(1, Ordering::Relaxed);
        let mut current = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        if current.as_ref().is_some_and(|sink| Arc::ptr_eq(sink, old)) {
            current.take();
        }
    }
}

#[test]
fn public_custom_endpoint_preserves_framing_ownership_and_attachment_identity() -> Result<()> {
    let driver = Arc::new(DatagramDriver::default());
    let channel = ALLBlue::open(CustomEndpoint::new(driver.clone()))?;
    assert!(channel.ble().is_none());
    let old = driver.sink()?;
    assert!(
        matches!(ALLBlue::open(CustomEndpoint::new(driver.clone())), Err(e) if e.code() == ErrorCode::Busy)
    );
    let packets = channel.watch_packets();
    channel.write(b"hello", WriteMode::Default)?;
    channel.write(b"!", WriteMode::Default)?;
    for expected in [b"hello".as_slice(), b"!"] {
        let received = packets.try_next()?.ok_or_else(Error::timeout)?;
        assert_eq!(received.data, expected);
        assert_eq!(received.remote_port, Some(1234));
    }
    old.disconnect(DisconnectReason::new(DisconnectKind::NetworkLost));
    channel.close()?;
    assert_eq!(
        channel.disconnect_reason().map(|r| r.kind),
        Some(DisconnectKind::NetworkLost)
    );
    assert_eq!(driver.closed.load(Ordering::Acquire), 0);
    let next = ALLBlue::open_with_config(
        CustomEndpoint::new(driver.clone()).with_ownership(DriverOwnership::Transferred),
        ChannelConfig::default(),
    )?;
    old.push_data(b"late");
    old.disconnect(DisconnectReason::new(DisconnectKind::PeerClosed));
    assert!(next.disconnect_reason().is_none());
    assert_eq!(next.try_read(&mut [0; 8])?, 0);
    next.write(b"new", WriteMode::Default)?;
    let mut buf = [0; 3];
    next.read_exact(&mut buf, Duration::from_secs(1))?;
    assert_eq!(&buf, b"new");
    next.close()?;
    drop(next);
    assert_eq!(driver.detached.load(Ordering::Acquire), 3);
    assert_eq!(driver.closed.load(Ordering::Acquire), 1);
    Ok(())
}
