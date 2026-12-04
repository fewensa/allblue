use super::{
    address::parse_address,
    scan::bytes,
    wait::{disconnected, io, lock, Link},
};
use crate::{
    BleConnection, Characteristic, DiscoveredService, NotificationHandler, Uuid, WriteControl,
    WritePropertyMode,
};
use allblue_core::{Error, ErrorCode, InboundSink, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, HSTRING},
    Devices::Bluetooth::{
        BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
        GenericAttributeProfile::*,
    },
    Foundation::{EventRegistrationToken, IPropertyValue, TypedEventHandler},
    Storage::Streams::DataWriter,
};

struct Handles {
    session: GattSession,
    device: BluetoothLEDevice,
    status: Option<EventRegistrationToken>,
    pdu: Option<EventRegistrationToken>,
    services: Vec<GattDeviceService>,
    chars: HashMap<(Uuid, Uuid), GattCharacteristic>,
    subscriptions: Vec<(GattCharacteristic, EventRegistrationToken)>,
}
impl Drop for Handles {
    fn drop(&mut self) {
        for (c, t) in self.subscriptions.drain(..) {
            let _ = c.RemoveValueChanged(t);
        }
        if let Some(t) = self.status.take() {
            let _ = self.device.RemoveConnectionStatusChanged(t);
        }
        if let Some(t) = self.pdu.take() {
            let _ = self.session.RemoveMaxPduSizeChanged(t);
        }
        self.chars.clear();
        for service in self.services.drain(..) {
            let _ = service.Close();
        }
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.device.Close();
    }
}

pub(super) struct Connection {
    link: Arc<Link>,
    handles: Mutex<Option<Handles>>,
    mtu: Arc<AtomicUsize>,
    services: Vec<DiscoveredService>,
}

fn success(status: GattCommunicationStatus) -> Result<()> {
    if status == GattCommunicationStatus::Success {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::Io,
            format!("GATT operation failed: {status:?}"),
        ))
    }
}

impl Connection {
    fn write_packet(
        &self,
        s: Uuid,
        c: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        control: Option<&crate::write_interrupt::Interrupt>,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        if let Some(control) = control {
            control.check()?;
        }
        let chr = self.characteristic(s, c)?;
        let mode = if property == WritePropertyMode::WithResponse {
            GattWriteOption::WriteWithResponse
        } else {
            GattWriteOption::WriteWithoutResponse
        };
        let writer = DataWriter::new().map_err(io)?;
        writer.WriteBytes(packet).map_err(io)?;
        let buffer = writer.DetachBuffer().map_err(io)?;
        let submit = || chr.WriteValueWithResultAndOptionAsync(&buffer, mode);
        let result = match control {
            Some(control) => self.link.write(control, submit, submitted)?,
            None => self.link.wait(submit(), None)?,
        };
        let status = result.Status().map_err(|e| {
            let e = io(e);
            if control.is_some() {
                e.with_delivery_unknown()
            } else {
                e
            }
        })?;
        if control.is_some() && status == GattCommunicationStatus::Unreachable {
            let error = if self.link.open() {
                Error::new(ErrorCode::Io, "GATT peer is unreachable")
            } else {
                disconnected()
            };
            return Err(error.with_delivery_unknown());
        }
        success(status)?;
        Ok(packet.len())
    }
    pub fn open(id: &str, timeout: Duration) -> Result<Self> {
        let deadline =
            Some(Instant::now().checked_add(timeout).ok_or_else(|| {
                Error::new(ErrorCode::InvalidArg, "Connect timeout out of range")
            })?);
        let link = Arc::new(Link::default());
        let op = if let Some(address) = parse_address(id) {
            BluetoothLEDevice::FromBluetoothAddressAsync(address)
        } else {
            BluetoothLEDevice::FromIdAsync(&HSTRING::from(id))
        };
        let device = link.wait(op, deadline)?;
        let session = device
            .BluetoothDeviceId()
            .map_err(io)
            .and_then(|id| link.wait(GattSession::FromDeviceIdAsync(&id), deadline))
            .inspect_err(|_| {
                let _ = device.Close();
            })?;
        let mut h = Handles {
            session,
            device,
            status: None,
            pdu: None,
            services: vec![],
            chars: HashMap::new(),
            subscriptions: vec![],
        };
        h.session.SetMaintainConnection(true).map_err(io)?;
        let mtu = Arc::new(AtomicUsize::new(0));
        let pdu = mtu.clone();
        h.pdu = Some(
            h.session
                .MaxPduSizeChanged(&TypedEventHandler::new(
                    move |session: &Option<GattSession>, _| {
                        if let Some(session) = session {
                            pdu.store(usize::from(session.MaxPduSize()?), Ordering::Release);
                        }
                        Ok(())
                    },
                ))
                .map_err(io)?,
        );
        let initial = usize::from(h.session.MaxPduSize().map_err(io)?);
        let _ = mtu.compare_exchange(0, initial, Ordering::AcqRel, Ordering::Acquire);
        let state = link.clone();
        h.status = Some(
            h.device
                .ConnectionStatusChanged(&TypedEventHandler::new(
                    move |dev: &Option<BluetoothLEDevice>, _| {
                        if let Some(dev) = dev {
                            if dev.ConnectionStatus()? == BluetoothConnectionStatus::Disconnected {
                                state.disconnect(allblue_core::DisconnectKind::BluetoothLinkLost);
                            }
                        }
                        Ok(())
                    },
                ))
                .map_err(io)?,
        );
        // Obtaining a device handle alone does not establish a radio link.
        let result = link.wait(
            h.device
                .GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached),
            deadline,
        )?;
        success(result.Status().map_err(io)?)?;
        h.services = result.Services().map_err(io)?.into_iter().collect();
        let mut services = Vec::new();
        for service in &h.services {
            let uuid = Uuid(service.Uuid().map_err(io)?.to_u128());
            let result = link.wait(
                service.GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached),
                deadline,
            )?;
            success(result.Status().map_err(io)?)?;
            let mut characteristics = Vec::new();
            for c in result.Characteristics().map_err(io)? {
                let id = Uuid(c.Uuid().map_err(io)?.to_u128());
                characteristics.push(Characteristic {
                    uuid: id,
                    properties: c.CharacteristicProperties().map_err(io)?.0 as u8,
                });
                h.chars.entry((uuid, id)).or_insert(c);
            }
            services.push(DiscoveredService {
                uuid,
                characteristics,
            });
        }
        Ok(Self {
            link,
            handles: Mutex::new(Some(h)),
            mtu,
            services,
        })
    }
    fn characteristic(&self, s: Uuid, c: Uuid) -> Result<GattCharacteristic> {
        if !self.link.open() {
            return Err(disconnected());
        }
        lock(&self.handles)
            .as_ref()
            .ok_or_else(disconnected)?
            .chars
            .get(&(s, c))
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown GATT characteristic"))
    }
}
impl BleConnection for Connection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        if self.link.open() {
            Ok(self.services.clone())
        } else {
            Err(disconnected())
        }
    }
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        self.link.attach(sink)
    }
    fn subscribe(&self, s: Uuid, c: Uuid, handler: NotificationHandler) -> Result<()> {
        let chr = self.characteristic(s, c)?;
        let props = chr.CharacteristicProperties().map_err(io)?;
        let mode = if props.contains(GattCharacteristicProperties::Notify) {
            GattClientCharacteristicConfigurationDescriptorValue::Notify
        } else {
            GattClientCharacteristicConfigurationDescriptorValue::Indicate
        };
        let t = chr
            .ValueChanged(&TypedEventHandler::new(
                move |_, args: &Option<GattValueChangedEventArgs>| {
                    if let Some(args) = args {
                        handler(&bytes(args.CharacteristicValue()?)?);
                    }
                    Ok(())
                },
            ))
            .map_err(io)?;
        let result = self
            .link
            .wait(
                chr.WriteClientCharacteristicConfigurationDescriptorAsync(mode),
                None,
            )
            .and_then(success);
        if result.is_ok() {
            if let Some(h) = lock(&self.handles).as_mut() {
                h.subscriptions.push((chr, t));
                return Ok(());
            }
        }
        let _ = chr.RemoveValueChanged(t);
        result.and(Err(disconnected()))
    }
    fn observed_limits(&self) -> (Option<usize>, Option<usize>) {
        let mtu = self.negotiated_mtu();
        ((mtu >= 23).then_some(mtu), None)
    }
    fn supports_mtu_updates(&self) -> bool {
        true
    }
    fn negotiated_mtu(&self) -> usize {
        self.mtu.load(Ordering::Acquire)
    }
    fn is_write_ready(&self) -> bool {
        self.link.open()
    }
    fn read_characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Read timeout out of range"))?;
        let chr = self.characteristic(service, characteristic)?;
        let result = self.link.wait(
            chr.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached),
            Some(deadline),
        )?;
        success(result.Status().map_err(io)?)?;
        bytes(result.Value().map_err(io)?).map_err(io)
    }

    fn read_rssi(&self) -> Result<i16> {
        let device = lock(&self.handles)
            .as_ref()
            .ok_or_else(disconnected)?
            .device
            .clone();
        let properties = device
            .DeviceInformation()
            .map_err(io)?
            .Properties()
            .map_err(io)?;
        let key = HSTRING::from("System.Devices.Aep.SignalStrength");
        if !properties.HasKey(&key).map_err(io)? {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "No signal strength reported for this endpoint",
            ));
        }
        let value: IPropertyValue = properties.Lookup(&key).and_then(|v| v.cast()).map_err(io)?;
        i16::try_from(value.GetInt32().map_err(io)?)
            .map_err(|_| Error::new(ErrorCode::Io, "Invalid signal strength"))
    }
    fn write_capabilities(&self, property: WritePropertyMode) -> allblue_core::WriteCapabilities {
        crate::write_interrupt::capabilities(property)
    }
    fn write_tracked(
        &self,
        s: Uuid,
        c: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        cancellation: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.write_packet(
            s,
            c,
            property,
            packet,
            Some(&crate::write_interrupt::Interrupt::Channel(
                cancellation.clone(),
            )),
            submitted,
        )
    }
    fn controlled_write_mtu(&self) -> Option<usize> {
        Some(self.negotiated_mtu())
    }
    fn write_with_control(
        &self,
        s: Uuid,
        c: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
        control: &WriteControl,
    ) -> Result<usize> {
        self.write_packet(
            s,
            c,
            property,
            packet,
            Some(&crate::write_interrupt::Interrupt::Deadline(
                control.clone(),
            )),
            &|| {},
        )
    }
    fn write(&self, s: Uuid, c: Uuid, property: WritePropertyMode, packet: &[u8]) -> Result<usize> {
        self.write_packet(s, c, property, packet, None, &|| {})
    }
    fn close(&self) -> Result<()> {
        self.link
            .disconnect(allblue_core::DisconnectKind::LocalClose);
        let handles = lock(&self.handles).take();
        drop(handles);
        Ok(())
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
