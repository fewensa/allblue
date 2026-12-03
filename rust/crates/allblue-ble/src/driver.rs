#![forbid(unsafe_code)]

use crate::{
    resolve_gatt_profile, Advertisement, BleEndpoint, DiscoveredService, ResolvedProfile, ScanSink,
    Uuid, WritePropertyMode,
};
use allblue_core::{
    Channel, DiscoveryBackend, Error, ErrorCode, InboundSink, RawDriver, Result, Transport,
};
use std::{any::Any, sync::Arc, time::Duration};

pub type NotificationHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// Platform adapter. Each successful connection and scan owns its own OS resources.
pub trait BleBackend: Send + Sync {
    fn devices(&self) -> Result<Vec<Advertisement>>;
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>>;
    fn connect_with_mtu(
        &self,
        device_id: &str,
        timeout: Duration,
        _preferred_mtu: Option<u16>,
    ) -> Result<Arc<dyn BleConnection>> {
        self.connect(device_id, timeout)
    }
    fn connect(&self, device_id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>>;
}

/// Operations on one connected peripheral. Methods may invoke callbacks synchronously.
pub trait BleConnection: Send + Sync {
    #[cfg(target_vendor = "apple")]
    fn corebluetooth_handles(&self) -> Result<(*mut std::ffi::c_void, *mut std::ffi::c_void)> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Expected CoreBluetooth connection",
        ))
    }
    fn services(&self) -> Result<Vec<DiscoveredService>>;
    /// Install readiness, link-loss and error callbacks. Fail if already disconnected.
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()>;
    /// Arm the callback before enabling the CCCD. Return after the OS confirms enablement.
    fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        handler: NotificationHandler,
    ) -> Result<()>;
    /// Select a single ordered event source before enabling multiple CCCDs.
    fn order_notifications(&self, _flow: Uuid, _data: Uuid) {}
    fn negotiated_mtu(&self) -> usize;
    fn read_characteristic(
        &self,
        _service: Uuid,
        _characteristic: Uuid,
        _timeout: Duration,
    ) -> Result<Vec<u8>> {
        Err(Error::new(ErrorCode::Unsupported, "GATT reads unavailable"))
    }
    fn read_rssi(&self) -> Result<i16>;
    fn is_write_ready(&self) -> bool;
    /// Return after OS acceptance (or acknowledgement for WithResponse).
    fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
    ) -> Result<usize>;
    /// Idempotent. Release all callbacks and handles, including after a partial open.
    fn close(&self) -> Result<()>;
}

pub struct BleChannelDriver {
    connection: Arc<dyn BleConnection>,
    profile: ResolvedProfile,
    characteristics: Vec<crate::Characteristic>,
}

impl BleChannelDriver {
    pub fn open(backend: &dyn BleBackend, endpoint: BleEndpoint) -> Result<Channel> {
        if endpoint.device_id.is_empty() {
            return Err(Error::new(ErrorCode::InvalidArg, "Device ID is empty"));
        }
        let connection = backend.connect_with_mtu(
            &endpoint.device_id,
            endpoint.connect_timeout,
            endpoint.preferred_mtu.map(|n| n.clamp(23, 517)),
        )?;
        Self::open_connection(connection, endpoint)
    }

    pub(crate) fn open_connection(
        connection: Arc<dyn BleConnection>,
        endpoint: BleEndpoint,
    ) -> Result<Channel> {
        let result = (|| {
            let services = connection.services()?;
            let profile = resolve_gatt_profile(&services, &endpoint)?;
            let characteristics = services
                .into_iter()
                .find(|s| s.uuid == profile.service_uuid)
                .map(|s| s.characteristics)
                .unwrap_or_default();
            let mut config = endpoint.channel;
            config.write_mode = profile.write_mode;
            Channel::open_with(config, |sink| {
                connection.attach(sink.clone())?;
                if let (Some(flow), Some(data)) = (profile.flow_uuid, profile.notify_uuid) {
                    connection.order_notifications(flow, data);
                }
                if let Some(flow) = profile.flow_uuid {
                    let sink = sink.clone();
                    let source = allblue_core::PacketSource {
                        service_uuid: profile.service_uuid.0,
                        characteristic_uuid: flow.0,
                    };
                    connection.subscribe(
                        profile.service_uuid,
                        flow,
                        Arc::new(move |b| sink.push_flow_packet(b, source)),
                    )?;
                }
                if let Some(notify) = profile.notify_uuid {
                    let source = allblue_core::PacketSource {
                        service_uuid: profile.service_uuid.0,
                        characteristic_uuid: notify.0,
                    };
                    connection.subscribe(
                        profile.service_uuid,
                        notify,
                        Arc::new(move |b| sink.push_packet(b, source)),
                    )?;
                }
                Ok(Box::new(Self {
                    connection: connection.clone(),
                    profile,
                    characteristics,
                }))
            })
        })();
        if result.is_err() {
            let _ = connection.close();
        }
        result
    }

    #[cfg(target_vendor = "apple")]
    pub fn corebluetooth_handles(&self) -> Result<(*mut std::ffi::c_void, *mut std::ffi::c_void)> {
        self.connection.corebluetooth_handles()
    }
    pub fn write_characteristic(
        channel: &Channel,
        data: &[u8],
        request: crate::BleWriteRequest,
    ) -> Result<()> {
        let driver = channel
            .driver_as::<Self>()
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Expected BLE channel"))?;
        let uuid = request
            .characteristic_uuid
            .unwrap_or(driver.profile.write_uuid);
        let property = match request.with_response {
            Some(true) => WritePropertyMode::WithResponse,
            Some(false) => WritePropertyMode::WithoutResponse,
            None if uuid == driver.profile.write_uuid => driver.profile.write_property,
            None => WritePropertyMode::Auto,
        };
        let characteristic = driver
            .characteristics
            .iter()
            .find(|c| c.uuid == uuid)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown characteristic"))?;
        let property = characteristic
            .write_property(property)
            .ok_or_else(|| Error::new(ErrorCode::Unsupported, "Unsupported write property"))?;
        channel.write_using(data, request.mode, &|_, packet| {
            driver
                .connection
                .write(driver.profile.service_uuid, uuid, property, packet)
        })
    }

    pub fn profile(&self) -> &ResolvedProfile {
        &self.profile
    }

    pub fn negotiated_mtu(&self) -> usize {
        self.connection.negotiated_mtu()
    }

    pub fn read_characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        self.connection
            .read_characteristic(service, characteristic, timeout)
    }

    pub fn read_rssi(&self) -> Result<i16> {
        self.connection.read_rssi()
    }
}

impl RawDriver for BleChannelDriver {
    fn transport(&self) -> Option<Transport> {
        Some(Transport::Ble)
    }
    fn max_packet_size(&self) -> usize {
        self.negotiated_mtu().saturating_sub(3).clamp(20, 512)
    }
    fn is_write_ready(&self) -> bool {
        self.connection.is_write_ready()
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.connection.write(
            self.profile.service_uuid,
            self.profile.write_uuid,
            self.profile.write_property,
            packet,
        )
    }
    fn close(&self) -> Result<()> {
        self.connection.close()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
