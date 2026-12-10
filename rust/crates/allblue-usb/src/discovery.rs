#![forbid(unsafe_code)]

use crate::{UsbEndpoint, UsbTransportBackend};
use allblue_core::{
    ALLBlueDevice, DeviceDetail, DeviceWatcher, DiscoverySink, Error, ErrorCode, Result, Transport,
    UsbDetail,
};
use std::sync::Arc;

pub type DeviceFilter = Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>;

pub trait UsbDeviceExt {
    fn to_endpoint(&self) -> Result<UsbEndpoint>;
}

impl UsbDeviceExt for ALLBlueDevice {
    fn to_endpoint(&self) -> Result<UsbEndpoint> {
        match (&self.transport, &self.detail) {
            (Transport::Usb, DeviceDetail::Usb(d)) => Ok(UsbEndpoint {
                device_id: Some(self.id.clone()),
                serial_number: d.serial_number.clone(),
                interface_number: d.interface_number,
                ..UsbEndpoint::default_for(d.vid, d.pid)
            }),
            _ => Err(Error::new(ErrorCode::InvalidArg, "Expected a USB device")),
        }
    }
}

pub(crate) fn device(id: String, name: Option<String>, detail: UsbDetail) -> ALLBlueDevice {
    ALLBlueDevice {
        id,
        name: name.and_then(allblue_core::sanitize_device_text),
        transport: Transport::Usb,
        detail: DeviceDetail::Usb(detail),
    }
}

// Backend records retain the raw serial for selectors. Publish only display text.
pub(crate) fn display_device(mut device: ALLBlueDevice) -> ALLBlueDevice {
    if let DeviceDetail::Usb(detail) = &mut device.detail {
        detail.serial_number = detail
            .serial_number
            .take()
            .and_then(allblue_core::sanitize_device_text);
    }
    device
}

pub fn devices(
    backend: &dyn UsbTransportBackend,
    filter: Option<DeviceFilter>,
) -> Result<Vec<ALLBlueDevice>> {
    let mut snapshot: Vec<_> = backend.devices()?.into_iter().map(display_device).collect();
    if let Some(filter) = filter {
        snapshot.retain(|d| filter(d));
    }
    Ok(snapshot)
}

struct FilteredSink {
    inner: Arc<dyn DiscoverySink>,
    filter: Option<DeviceFilter>,
}

impl DiscoverySink for FilteredSink {
    fn push_device(&self, device: ALLBlueDevice) {
        let device = display_device(device);
        if self.filter.as_ref().is_none_or(|filter| filter(&device)) {
            self.inner.push_device(device);
        }
    }
    fn complete(&self) {
        self.inner.complete();
    }
    fn report_error(&self, err: Error) {
        self.inner.report_error(err);
    }
}

/// Start discovery with display-safe USB descriptors.
pub fn start_scan(
    backend: &dyn UsbTransportBackend,
    sink: Arc<dyn DiscoverySink>,
    filter: Option<DeviceFilter>,
) -> Result<Box<dyn allblue_core::DiscoveryBackend>> {
    backend.start_scan(Arc::new(FilteredSink {
        inner: sink,
        filter,
    }))
}

pub fn discover(
    backend: &dyn UsbTransportBackend,
    filter: Option<DeviceFilter>,
) -> Result<DeviceWatcher> {
    DeviceWatcher::open(256, None, |sink| start_scan(backend, sink, filter))
}
