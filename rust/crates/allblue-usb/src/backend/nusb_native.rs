#![forbid(unsafe_code)]

use crate::{
    config::{select_endpoints, UsbInterface},
    discovery::device,
    driver::desktop::{claim_with_timeout, io_error, until_stopped, Worker},
    UsbConnection, UsbDetail, UsbEndpoint, UsbTransportBackend,
};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
};
use async_channel::Receiver;
use futures_lite::{future, StreamExt};
use nusb::{
    hotplug::{HotplugEvent, HotplugWatch},
    transfer::{EndpointType, Queue, RequestBuffer, TransferError},
    DeviceId, DeviceInfo, Interface,
};
use std::{collections::HashSet, sync::Arc, time::Duration};

pub struct NativeUsbBackend;

fn device_id(info: &DeviceInfo) -> String {
    #[cfg(windows)]
    {
        info.instance_id().to_string_lossy().to_ascii_uppercase()
    }
    #[cfg(not(windows))]
    {
        format!("usb:{}:{}", info.bus_number(), info.device_address())
    }
}

fn describe(info: &DeviceInfo) -> ALLBlueDevice {
    device(
        device_id(info),
        info.product_string().map(str::to_owned),
        UsbDetail {
            vid: info.vendor_id(),
            pid: info.product_id(),
            serial_number: info.serial_number().map(str::to_owned),
            interface_number: None,
            ..Default::default()
        },
    )
}

impl UsbTransportBackend for NativeUsbBackend {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
        Ok(nusb::list_devices()
            .map_err(io_error)?
            .map(|info| describe(&info))
            .collect())
    }

    fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        // Register before enumeration so an arrival during the snapshot is retained.
        let mut events = nusb::watch_devices().map_err(io_error)?;
        let mut known = HashSet::new();
        for info in nusb::list_devices().map_err(io_error)? {
            known.insert(info.id());
            sink.push_device(describe(&info));
        }
        let worker = Worker::start("usb-hotplug", move |stop| {
            future::block_on(async {
                while let Some(Some(event)) = until_stopped(&stop, events.next()).await {
                    match event {
                        HotplugEvent::Connected(info) if known.insert(info.id()) => {
                            sink.push_device(describe(&info))
                        }
                        HotplugEvent::Disconnected(id) => {
                            known.remove(&id);
                        }
                        _ => {}
                    }
                }
            })
        })?;
        Ok(Box::new(worker))
    }

    fn connect(
        &self,
        endpoint: &UsbEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn UsbConnection>> {
        let options = endpoint.clone();
        let (interface, output, input) =
            claim_with_timeout(endpoint.open_timeout, move || claim(&options))?;
        let worker = Worker::start("usb-in", move |stop| {
            future::block_on(input.run(&stop, sink.as_ref()));
        })?;
        Ok(Arc::new(NativeConnection {
            interface,
            output,
            worker,
        }))
    }
}

enum Input {
    Bulk(Queue<RequestBuffer>),
    WriteOnly(HotplugWatch, DeviceId),
}

fn claim(endpoint: &UsbEndpoint) -> Result<(Interface, u8, Input)> {
    let info = nusb::list_devices()
        .map_err(io_error)?
        .find(|i| {
            endpoint.matches(i.vendor_id(), i.product_id(), i.serial_number())
                && endpoint.matches_id(&device_id(i))
        })
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "USB device not found"))?;
    let device = info.open().map_err(io_error)?;
    if let Some(value) = endpoint.configuration_value {
        if device
            .active_configuration()
            .map(|cfg| cfg.configuration_value())
            .ok()
            != Some(value)
        {
            device.set_configuration(value).map_err(io_error)?;
        }
    }
    let config = device
        .active_configuration()
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    let selected = select_endpoints(
        endpoint,
        config.interface_alt_settings().map(|alt| UsbInterface {
            number: alt.interface_number(),
            alternate: alt.alternate_setting(),
            class: alt.class(),
            bulk_endpoints: alt
                .endpoints()
                .filter(|ep| ep.transfer_type() == EndpointType::Bulk)
                .map(|ep| ep.address())
                .collect(),
        }),
    )?;
    let events = if selected.input.is_none() {
        Some(nusb::watch_devices().map_err(io_error)?)
    } else {
        None
    };
    let interface = if endpoint.detach_kernel_driver == Some(false) {
        device.claim_interface(selected.interface)
    } else {
        device.detach_and_claim_interface(selected.interface)
    }
    .map_err(io_error)?;
    if selected.alternate != 0 || endpoint.alternate_setting.is_some() {
        interface
            .set_alt_setting(selected.alternate)
            .map_err(io_error)?;
    }
    let input = match (selected.input, events) {
        (Some(address), _) => {
            let mut queue = interface.bulk_in_queue(address);
            for _ in 0..4 {
                queue.submit(RequestBuffer::new(READ_SIZE));
            }
            Input::Bulk(queue)
        }
        (_, Some(watch)) => Input::WriteOnly(watch, info.id()),
        _ => {
            return Err(Error::new(
                ErrorCode::Internal,
                "Missing disconnect watcher",
            ))
        }
    };
    Ok((interface, selected.output, input))
}

const READ_SIZE: usize = 16 * 1024;

impl Input {
    async fn run(self, stop: &Receiver<()>, sink: &dyn InboundSink) {
        match self {
            Self::Bulk(mut queue) => {
                while let Some(completion) = until_stopped(stop, queue.next_complete()).await {
                    if !completion.data.is_empty() {
                        sink.push_data(&completion.data);
                    }
                    if let Err(e) = completion.status {
                        if e == TransferError::Disconnected {
                            crate::driver::device_removed(sink, transfer_error(e));
                        } else {
                            sink.report_error(transfer_error(e));
                        }
                        break;
                    }
                    queue.submit(RequestBuffer::reuse(completion.data, READ_SIZE));
                }
            }
            Self::WriteOnly(mut watch, id) => {
                while let Some(Some(event)) = until_stopped(stop, watch.next()).await {
                    if matches!(event, HotplugEvent::Disconnected(gone) if gone == id) {
                        crate::driver::device_removed(sink, Error::disconnected());
                        break;
                    }
                }
            }
        }
    }
}

struct NativeConnection {
    interface: Interface,
    output: u8,
    worker: Worker,
}

fn transfer_error(error: TransferError) -> Error {
    match error {
        TransferError::Disconnected | TransferError::Cancelled => Error::disconnected(),
        _ => Error::new(ErrorCode::Io, error.to_string()),
    }
}

impl UsbConnection for NativeConnection {
    fn max_packet_size(&self) -> usize {
        64 * 1024
    }

    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        future::block_on(async {
            let write = async {
                self.interface
                    .bulk_out(self.output, bytes.to_vec())
                    .await
                    .into_result()
                    .map(|r| r.actual_length())
                    .map_err(transfer_error)
            };
            let timeout = async {
                futures_timer::Delay::new(Duration::from_secs(5)).await;
                Err(Error::new(ErrorCode::Timeout, "USB write timed out"))
            };
            until_stopped(self.worker.cancellation(), future::or(write, timeout))
                .await
                .ok_or_else(Error::disconnected)?
        })
    }

    fn close(&self) -> Result<()> {
        self.worker.stop();
        Ok(())
    }
}
