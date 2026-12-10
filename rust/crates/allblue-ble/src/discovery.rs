#![forbid(unsafe_code)]

use crate::{BleBackend, BleEndpoint};
use allblue_core::{
    ALLBlueDevice, BleDetail, DeviceDetail, DeviceWatcher, DiscoverySink, Error, ErrorCode, Result,
    Transport,
};
use std::sync::Arc;

/// Complete device snapshot. The adapter combines advertisement and scan-response fields by ID.
#[derive(Clone, Debug)]
pub struct Advertisement {
    pub id: String,
    pub name: Option<String>,
    pub detail: BleDetail,
}

impl From<Advertisement> for ALLBlueDevice {
    fn from(mut ad: Advertisement) -> Self {
        ad.detail.local_name = ad
            .detail
            .local_name
            .and_then(allblue_core::sanitize_device_text);
        Self {
            id: ad.id,
            name: ad.name.and_then(allblue_core::sanitize_device_text),
            transport: Transport::Ble,
            detail: DeviceDetail::Ble(ad.detail),
        }
    }
}

/// Convert a unified discovery result into a BLE endpoint with automatic profile selection.
pub trait BleDeviceExt {
    fn to_endpoint(&self) -> Result<BleEndpoint>;
}

impl BleDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<BleEndpoint> {
        if self.transport != Transport::Ble || !matches!(self.detail, DeviceDetail::Ble(_)) {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Device is not a BLE peripheral",
            ));
        }
        Ok(BleEndpoint::new(self.id.clone()))
    }
}

pub type DeviceFilter = Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>;

pub trait ScanSink: Send + Sync {
    fn advertisement(&self, ad: Advertisement);
    fn report_error(&self, error: Error);
}

pub fn devices(
    backend: &dyn BleBackend,
    filter: Option<DeviceFilter>,
) -> Result<Vec<ALLBlueDevice>> {
    Ok(backend
        .devices()?
        .into_iter()
        .map(ALLBlueDevice::from)
        .filter(|device| filter.as_ref().is_none_or(|f| f(device)))
        .collect())
}

struct FilteredScan {
    sink: Arc<dyn DiscoverySink>,
    filter: Option<DeviceFilter>,
}

impl ScanSink for FilteredScan {
    fn advertisement(&self, ad: Advertisement) {
        let device = ad.into();
        if self.filter.as_ref().is_none_or(|f| f(&device)) {
            self.sink.push_device(device);
        }
    }

    fn report_error(&self, error: Error) {
        self.sink.report_error(error);
    }
}

pub fn discover(backend: &dyn BleBackend, filter: Option<DeviceFilter>) -> Result<DeviceWatcher> {
    DeviceWatcher::open(256, None, |sink| {
        backend.start_scan(Arc::new(FilteredScan { sink, filter }))
    })
}
