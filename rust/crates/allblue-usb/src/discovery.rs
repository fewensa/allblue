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

pub(crate) fn device(id: String, name: Option<String>, mut detail: UsbDetail) -> ALLBlueDevice {
    detail.serial_number = detail
        .serial_number
        .and_then(allblue_core::sanitize_device_text);
    ALLBlueDevice {
        id,
        name: name.and_then(allblue_core::sanitize_device_text),
        transport: Transport::Usb,
        detail: DeviceDetail::Usb(detail),
    }
}

pub fn devices(
    backend: &dyn UsbTransportBackend,
    filter: Option<DeviceFilter>,
) -> Result<Vec<ALLBlueDevice>> {
    let mut snapshot = backend.devices()?;
    if let Some(filter) = filter {
        snapshot.retain(|d| filter(d));
    }
    Ok(snapshot)
}

struct FilteredSink {
    inner: Arc<dyn DiscoverySink>,
    filter: DeviceFilter,
}

impl DiscoverySink for FilteredSink {
    fn push_device(&self, device: ALLBlueDevice) {
        if (self.filter)(&device) {
            self.inner.push_device(device);
        }
    }
    fn report_error(&self, err: Error) {
        self.inner.report_error(err);
    }
}

pub fn discover(
    backend: &dyn UsbTransportBackend,
    filter: Option<DeviceFilter>,
) -> Result<DeviceWatcher> {
    DeviceWatcher::open(256, None, |sink| {
        let sink: Arc<dyn DiscoverySink> = match filter {
            Some(filter) => Arc::new(FilteredSink {
                inner: sink,
                filter,
            }),
            None => sink,
        };
        backend.start_scan(sink)
    })
}
