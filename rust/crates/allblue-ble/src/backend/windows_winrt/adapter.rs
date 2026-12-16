use super::{
    address::format_address,
    connection::Connection,
    scan,
    wait::{io, Link},
};
use crate::{Advertisement, BleBackend, BleConnection, BleDetail, ScanSink};
use allblue_core::{DiscoveryBackend, Result};
use std::{sync::Arc, time::Duration};
use windows::Devices::{
    Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice},
    Enumeration::DeviceInformation,
};

#[derive(Default)]
pub struct WindowsWinrtBackend;

pub fn default_backend() -> WindowsWinrtBackend {
    WindowsWinrtBackend
}

pub(super) fn snapshot(address: u64) -> Advertisement {
    Advertisement {
        id: format_address(address),
        name: None,
        detail: BleDetail {
            address: Some(format_address(address)),
            rssi: 0,
            connectable: true,
            service_uuids: vec![],
            manufacturer_data: vec![],
            ..Default::default()
        },
    }
}

impl BleBackend for WindowsWinrtBackend {
    fn adapter_state(&self) -> Result<crate::BleAdapterState> {
        Ok(super::observation::snapshot())
    }
    fn devices(&self) -> Result<Vec<Advertisement>> {
        let link = Arc::new(Link::default());
        let filter = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        )
        .map_err(io)?;
        let infos = link.wait(DeviceInformation::FindAllAsyncAqsFilter(&filter), None)?;
        let mut devices = Vec::new();
        for info in infos {
            let device = link.wait(
                BluetoothLEDevice::FromIdAsync(&info.Id().map_err(io)?),
                None,
            )?;
            let mut ad = snapshot(device.BluetoothAddress().map_err(io)?);
            ad.name = allblue_core::sanitize_device_text(info.Name().map_err(io)?.to_string());
            device.Close().map_err(io)?;
            devices.push(ad);
        }
        Ok(devices)
    }
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        scan::start(sink)
    }
    fn connect(&self, id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        Ok(Arc::new(Connection::open(id, timeout)?))
    }
}
