use super::{
    adapter::snapshot,
    wait::{io, lock},
};
use crate::{Advertisement, ScanSink, Uuid};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use windows::{
    Devices::Bluetooth::{Advertisement::*, BluetoothError},
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Storage::Streams::{DataReader, IBuffer},
};

pub(super) fn bytes(buf: IBuffer) -> windows::core::Result<Vec<u8>> {
    let mut data = vec![0; buf.Length()? as usize];
    DataReader::FromBuffer(&buf)?.ReadBytes(&mut data)?;
    Ok(data)
}

fn merge(
    cache: &Mutex<HashMap<u64, Advertisement>>,
    args: &BluetoothLEAdvertisementReceivedEventArgs,
) -> windows::core::Result<Advertisement> {
    let address = args.BluetoothAddress()?;
    let packet = args.Advertisement()?;
    let mut cache = lock(cache);
    let ad = cache.entry(address).or_insert_with(|| snapshot(address));
    ad.detail.rssi = args.RawSignalStrengthInDBm()?;
    if let Ok(power) = args.TransmitPowerLevelInDBm().and_then(|n| n.Value()) {
        ad.detail.tx_power_level = Some(power);
    }
    let kind = args.AdvertisementType()?;
    if kind != BluetoothLEAdvertisementType::ScanResponse {
        ad.detail.connectable = args.IsConnectable().unwrap_or(matches!(
            kind,
            BluetoothLEAdvertisementType::ConnectableDirected
                | BluetoothLEAdvertisementType::ConnectableUndirected
        ));
    }
    if let Some(name) = allblue_core::sanitize_device_text(packet.LocalName()?.to_string()) {
        ad.detail.local_name = Some(name);
    }
    for guid in packet.ServiceUuids()? {
        let id = Uuid(guid.to_u128()).to_string();
        if !ad.detail.service_uuids.contains(&id) {
            ad.detail.service_uuids.push(id);
        }
    }
    // GAP service-data sections prefix the payload with a little-endian UUID.
    for (kind, width) in [(0x16, 2), (0x20, 4), (0x21, 16)] {
        for field in packet.GetSectionsByType(kind)? {
            let raw = bytes(field.Data()?)?;
            let Some((id, payload)) = raw.split_at_checked(width) else {
                continue;
            };
            let mut little = [0; 16];
            little[..width].copy_from_slice(id);
            let value = u128::from_le_bytes(little);
            let uuid = if width == 16 {
                Uuid(value)
            } else {
                Uuid::assigned(value as u32)
            }
            .to_string();
            if let Some((_, data)) = ad
                .detail
                .service_data
                .iter_mut()
                .find(|(key, _)| *key == uuid)
            {
                *data = payload.to_vec();
            } else {
                ad.detail.service_data.push((uuid, payload.to_vec()));
            }
        }
    }
    let mut records = Vec::new();
    for field in packet.ManufacturerData()? {
        records.push((field.CompanyId()?, bytes(field.Data()?)?));
    }
    // A scan response can supplement the advertisement. Replace that company's
    // previous batch, retaining distinct frames in this event and their order.
    if !records.is_empty() {
        ad.detail
            .manufacturer_data
            .retain(|(id, _)| !records.iter().any(|(new_id, _)| id == new_id));
        ad.detail.manufacturer_data.extend(records);
    }
    Ok(ad.clone())
}
struct Scan {
    watcher: BluetoothLEAdvertisementWatcher,
    tokens: Mutex<Option<(EventRegistrationToken, EventRegistrationToken)>>,
}
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        if let Some((received, stopped)) = lock(&self.tokens).take() {
            let _ = self.watcher.RemoveReceived(received);
            let _ = self.watcher.RemoveStopped(stopped);
            let _ = self.watcher.Stop();
        }
    }
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.stop();
    }
}
pub(super) fn start(sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
    let watcher = BluetoothLEAdvertisementWatcher::new().map_err(io)?;
    watcher
        .SetScanningMode(BluetoothLEScanningMode::Active)
        .map_err(io)?;
    let cache = Mutex::new(HashMap::new());
    let events = sink.clone();
    let received = watcher
        .Received(&TypedEventHandler::new(
            move |_, args: &Option<BluetoothLEAdvertisementReceivedEventArgs>| {
                if let Some(args) = args {
                    match merge(&cache, args) {
                        Ok(ad) => events.advertisement(ad),
                        Err(e) => events.report_error(io(e)),
                    }
                }
                Ok(())
            },
        ))
        .map_err(io)?;
    let stopped = watcher
        .Stopped(&TypedEventHandler::new(
            move |_, args: &Option<BluetoothLEAdvertisementWatcherStoppedEventArgs>| {
                if let Some(args) = args {
                    let error = args.Error()?;
                    if error != BluetoothError::Success {
                        sink.report_error(Error::new(
                            ErrorCode::Io,
                            format!("Bluetooth scan stopped: {error:?}"),
                        ));
                    }
                }
                Ok(())
            },
        ))
        .map_err(|e| {
            let _ = watcher.RemoveReceived(received);
            io(e)
        })?;
    let scan = Scan {
        watcher,
        tokens: Mutex::new(Some((received, stopped))),
    };
    scan.watcher.Start().map_err(io)?;
    Ok(Box::new(scan))
}
