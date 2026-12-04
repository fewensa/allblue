#![forbid(unsafe_code)]

use crate::{
    resolve_gatt_profile, Advertisement, BleEndpoint, BleReadControl, BleReadMatcher,
    BleReadOperation, BleReadPolicy, DiscoveredService, ResolvedProfile, ScanSink, Uuid,
    WriteControl, WritePropertyMode,
};
use allblue_core::{
    Channel, DiscoveryBackend, Error, ErrorCode, InboundSink, RawDriver, Result, Transport,
};
use std::{any::Any, sync::Arc, time::Duration};

pub type NotificationHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// Platform adapter. Each successful connection and scan owns its own OS resources.
pub trait BleBackend: Send + Sync {
    fn adapter_state(&self) -> Result<crate::BleAdapterState> {
        Ok(crate::BleAdapterState::Unknown)
    }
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
    fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        (None, None)
    }
    fn supports_mtu_updates(&self) -> bool {
        false
    }
    fn read_characteristic(
        &self,
        _service: Uuid,
        _characteristic: Uuid,
        _timeout: Duration,
    ) -> Result<Vec<u8>> {
        Err(Error::new(ErrorCode::Unsupported, "GATT reads unavailable"))
    }
    /// Start a read without pausing notifications. Unsupported by default.
    fn begin_read(
        &self,
        _service: Uuid,
        _characteristic: Uuid,
        _policy: BleReadPolicy,
    ) -> Result<BleReadOperation> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Notification-preserving GATT reads unavailable",
        ))
    }

    /// Queue a read with a total deadline, cancellation, and optional reply matcher.
    ///
    /// The operation handle reports native admission errors as well as read results.
    /// On a subscribed characteristic an absent matcher returns `Unsupported`
    /// without changing notification state. Unsupported by default.
    fn begin_read_with_control(
        &self,
        _service: Uuid,
        _characteristic: Uuid,
        _matcher: Option<BleReadMatcher>,
        _control: &BleReadControl,
    ) -> Result<BleReadOperation> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Controlled GATT reads unavailable",
        ))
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
    /// Return the confirmation supplied by this connection for the selected property.
    fn write_capabilities(&self, property: WritePropertyMode) -> allblue_core::WriteCapabilities {
        allblue_core::WriteCapabilities {
            confirmation: if property == WritePropertyMode::WithResponse {
                allblue_core::WriteConfirmation::PeerAcknowledged
            } else {
                allblue_core::WriteConfirmation::OsAccepted
            },
            ..Default::default()
        }
    }

    fn write_tracked(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        cancel: &allblue_core::WriteCancellation,
        _submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancel.check()?;
        self.write(service, characteristic, property, packet)
    }

    /// Current MTU for a controlled write, or `None` if unsupported.
    /// Must be callable without waiting on the native operation queue.
    fn controlled_write_mtu(&self) -> Option<usize> {
        None
    }
    /// Write one packet with an operation deadline and cancellation, including
    /// any native readiness wait. A failed submission with uncertain delivery sets `Error::delivery_unknown`.
    fn write_with_control(
        &self,
        _service: Uuid,
        _characteristic: Uuid,
        _property: WritePropertyMode,
        _packet: &[u8],
        _control: &WriteControl,
    ) -> Result<usize> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Controlled GATT writes unavailable",
        ))
    }
    /// Idempotent. Release all callbacks and handles, including after a partial open.
    fn close(&self) -> Result<()>;
}

pub struct BleChannelDriver {
    connection: Arc<dyn BleConnection>,
    profile: ResolvedProfile,
    services: Vec<crate::DiscoveredService>,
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
                    services,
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
        Self::write_prepared(channel.prepare_write(), data, request, None)?
            .error
            .map_or(Ok(()), Err)
    }

    pub fn write_prepared(
        prepared: allblue_core::PreparedWrite,
        data: &[u8],
        request: crate::BleWriteRequest,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> Result<allblue_core::WriteReport> {
        let channel = prepared.channel().clone();
        let driver = channel
            .driver_as::<Self>()
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Expected BLE channel"))?;
        let (uuid, property) = driver.write_target(request)?;
        Ok(prepared.execute_using(
            data,
            request.mode,
            driver.connection.write_capabilities(property),
            &|packet, cancel, notify| {
                driver.connection.write_tracked(
                    driver.profile.service_uuid,
                    uuid,
                    property,
                    packet,
                    cancel,
                    notify,
                )
            },
            submitted,
        ))
    }

    /// Write through the channel's existing packet sizing and flow control.
    /// The deadline covers the entire message, and cancellation leaves the link open.
    pub fn write_characteristic_with_control(
        channel: &Channel,
        data: &[u8],
        request: crate::BleWriteRequest,
        control: &WriteControl,
    ) -> Result<()> {
        let driver = channel
            .driver_as::<Self>()
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Expected BLE channel"))?;
        let (uuid, property) = driver.write_target(request)?;
        let mtu = driver.connection.controlled_write_mtu().ok_or_else(|| {
            Error::new(ErrorCode::Unsupported, "Controlled GATT writes unavailable")
        })?;
        channel.write_using_with_control(
            data,
            request.mode,
            control,
            mtu.saturating_sub(3).clamp(20, 512),
            &|_, packet| {
                driver.connection.write_with_control(
                    driver.profile.service_uuid,
                    uuid,
                    property,
                    packet,
                    control,
                )
            },
        )
    }

    fn write_target(&self, request: crate::BleWriteRequest) -> Result<(Uuid, WritePropertyMode)> {
        let uuid = request
            .characteristic_uuid
            .unwrap_or(self.profile.write_uuid);
        let property = match request.with_response {
            Some(true) => WritePropertyMode::WithResponse,
            Some(false) => WritePropertyMode::WithoutResponse,
            None if uuid == self.profile.write_uuid => self.profile.write_property,
            None => WritePropertyMode::Auto,
        };
        let characteristic = self
            .services
            .iter()
            .filter(|s| s.uuid == self.profile.service_uuid)
            .flat_map(|s| &s.characteristics)
            .find(|c| c.uuid == uuid)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown characteristic"))?;
        let property = characteristic
            .write_property(property)
            .ok_or_else(|| Error::new(ErrorCode::Unsupported, "Unsupported write property"))?;
        Ok((uuid, property))
    }

    pub fn profile(&self) -> &ResolvedProfile {
        &self.profile
    }

    pub fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        self.connection.observed_limits()
    }
    pub fn supports_mtu_updates(&self) -> bool {
        self.connection.supports_mtu_updates()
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

    /// Read exactly once. A missing service UUID is resolved across the complete connection.
    pub fn read_value(
        &self,
        characteristic: Uuid,
        service: Option<Uuid>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let mut matches = self
            .services
            .iter()
            .filter(|s| service.is_none_or(|id| id == s.uuid))
            .flat_map(|s| {
                s.characteristics
                    .iter()
                    .filter(move |c| c.uuid == characteristic)
                    .map(move |c| (s.uuid, c))
            });
        let (service, target) = matches
            .next()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown GATT characteristic"))?;
        if matches.next().is_some() {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Ambiguous GATT characteristic",
            ));
        }
        if !target.can_read() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Characteristic is not readable",
            ));
        }
        self.read_characteristic(service, characteristic, timeout)
    }

    /// Start a read that leaves application notifications enabled.
    pub fn begin_read(
        &self,
        service: Uuid,
        characteristic: Uuid,
        policy: BleReadPolicy,
    ) -> Result<BleReadOperation> {
        self.connection.begin_read(service, characteristic, policy)
    }

    /// Queue a read with an operation deadline and cancellation.
    pub fn begin_read_with_control(
        &self,
        service: Uuid,
        characteristic: Uuid,
        matcher: Option<BleReadMatcher>,
        control: &BleReadControl,
    ) -> Result<BleReadOperation> {
        self.connection
            .begin_read_with_control(service, characteristic, matcher, control)
    }

    pub fn read_rssi(&self) -> Result<i16> {
        self.connection.read_rssi()
    }
}

impl allblue_core::RawBleCapability for BleChannelDriver {
    fn profile_info(&self) -> Result<ResolvedProfile> {
        Ok(self.profile().clone())
    }
    fn read_value(
        &self,
        characteristic: Uuid,
        service: Option<Uuid>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        self.read_value(characteristic, service, timeout)
    }
    fn mtu(&self, peer_limit: Option<usize>) -> Result<crate::BleMtu> {
        let (att_mtu, max_write_payload) = self.observed_limits();
        let mut effective_payload = self.max_packet_size();
        if self.profile().write_mode == allblue_core::WriteMode::IvtFf03 {
            effective_payload = effective_payload.min(peer_limit.unwrap_or(usize::MAX));
        }
        Ok(crate::BleMtu {
            att_mtu,
            max_write_payload,
            peer_limit,
            effective_payload,
        })
    }
    fn supports_mtu_updates(&self) -> bool {
        self.supports_mtu_updates()
    }
}

impl RawDriver for BleChannelDriver {
    fn ble_capability(&self) -> Option<&dyn allblue_core::RawBleCapability> {
        Some(self)
    }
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
    fn write_capabilities(&self) -> allblue_core::WriteCapabilities {
        self.connection
            .write_capabilities(self.profile.write_property)
    }
    fn write_packet_tracked(
        &self,
        packet: &[u8],
        cancel: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.connection.write_tracked(
            self.profile.service_uuid,
            self.profile.write_uuid,
            self.profile.write_property,
            packet,
            cancel,
            submitted,
        )
    }
    fn close(&self) -> Result<()> {
        self.connection.close()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
