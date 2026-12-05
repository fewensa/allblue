use allblue::{
    ALLBlue, BleMtu, CustomDriver, CustomEndpoint, ErrorCode, InboundSink, RawBleCapability,
    RawDriver, ResolvedProfile, Result, Transport, Uuid, WriteMode, WritePropertyMode,
};
use std::any::Any;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

struct VendorConnection {
    att: AtomicUsize,
    closed: AtomicUsize,
}
impl RawDriver for VendorConnection {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        self.att.load(Ordering::Acquire) - 3
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        Ok(bytes.len())
    }
    fn ble_capability(&self) -> Option<&dyn RawBleCapability> {
        Some(self)
    }
    fn close(&self) -> Result<()> {
        self.closed.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl CustomDriver for VendorConnection {
    fn attach(&self, _: Arc<dyn InboundSink>) -> Result<()> {
        Ok(())
    }
    fn detach(&self, _: &Arc<dyn InboundSink>) {}
}
impl RawBleCapability for VendorConnection {
    fn profile_info(&self) -> Result<ResolvedProfile> {
        Ok(ResolvedProfile {
            service_uuid: Uuid::assigned(0xff00),
            write_uuid: Uuid::assigned(0xff02),
            notify_uuid: Some(Uuid::assigned(0xff01)),
            flow_uuid: None,
            write_mode: WriteMode::Chunked,
            write_property: WritePropertyMode::WithResponse,
        })
    }
    fn read_value(&self, id: Uuid, service: Option<Uuid>, _: Duration) -> Result<Vec<u8>> {
        assert_eq!(service, Some(Uuid::assigned(0xff00)));
        assert_eq!(id, Uuid::assigned(0xff01));
        Ok(b"vendor-value".to_vec())
    }
    fn mtu(&self, peer_limit: Option<usize>) -> Result<BleMtu> {
        let att = self.att.load(Ordering::Acquire);
        Ok(BleMtu {
            att_mtu: Some(att),
            max_write_payload: Some(att - 3),
            peer_limit,
            effective_payload: att - 3,
        })
    }
    fn supports_mtu_updates(&self) -> bool {
        true
    }
}

#[test]
fn existing_gatt_connection_supplies_the_public_typed_channel() -> Result<()> {
    let vendor = Arc::new(VendorConnection {
        att: AtomicUsize::new(23),
        closed: AtomicUsize::new(0),
    });
    let ch = ALLBlue::open(CustomEndpoint::new(vendor.clone()))?;
    let ble = ch.ble().ok_or_else(allblue::Error::disconnected)?;
    let profile = ble.profile_info()?;
    assert_eq!(
        ble.read_characteristic(
            Uuid::assigned(0xff01),
            Some(profile.service_uuid),
            Duration::from_secs(1)
        )?,
        b"vendor-value"
    );
    let changes = ble.watch_mtu()?;
    assert_eq!(changes.next(Duration::from_secs(1))?.effective_payload, 20);
    vendor.att.store(77, Ordering::Release);
    assert_eq!(changes.next(Duration::from_secs(2))?.effective_payload, 74);
    ch.close()?;
    assert!(matches!(ble.mtu(), Err(error) if error.code() == ErrorCode::Disconnected));
    changes.cancel();
    assert!(
        matches!(changes.next(Duration::ZERO), Err(error) if error.code() == ErrorCode::Cancelled)
    );
    assert_eq!(vendor.closed.load(Ordering::Relaxed), 0);
    Ok(())
}
