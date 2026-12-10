#![forbid(unsafe_code)]

use crate::{UsbConnection, UsbEndpoint, UsbTransportBackend};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
};
use std::sync::Arc;

pub struct LibusbBackend;

#[cfg(not(all(
    feature = "libusb",
    any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        windows
    )
)))]
impl UsbTransportBackend for LibusbBackend {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
        Err(unavailable())
    }
    fn start_scan(&self, _: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        Err(unavailable())
    }
    fn connect(&self, _: &UsbEndpoint, _: Arc<dyn InboundSink>) -> Result<Arc<dyn UsbConnection>> {
        Err(unavailable())
    }
}

#[cfg(not(all(
    feature = "libusb",
    any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        windows
    )
)))]
fn unavailable() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "libusb backend is unavailable in this build",
    )
}

#[cfg(all(
    feature = "libusb",
    any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        windows
    )
))]
mod enabled {
    use super::*;
    use crate::{
        config::{select_endpoints, BulkEndpoints, UsbInterface},
        discovery::device,
        driver::desktop::{claim_with_timeout, io_error, until_stopped, Worker},
        UsbDetail,
    };
    use futures_lite::{future, StreamExt};
    use rusb::{Context, Device, DeviceDescriptor, DeviceHandle, UsbContext};
    use std::{
        collections::HashSet,
        time::{Duration, Instant},
    };

    fn error(err: rusb::Error) -> Error {
        let code = match err {
            rusb::Error::NoDevice => ErrorCode::Disconnected,
            rusb::Error::Access => ErrorCode::Permission,
            rusb::Error::NotFound => ErrorCode::NotFound,
            rusb::Error::Busy => ErrorCode::Busy,
            rusb::Error::Timeout => ErrorCode::Timeout,
            rusb::Error::InvalidParam => ErrorCode::InvalidArg,
            rusb::Error::NotSupported => ErrorCode::Unsupported,
            _ => ErrorCode::Io,
        };
        Error::new(code, err.to_string())
    }

    fn describe(dev: &Device<Context>, desc: &DeviceDescriptor) -> ALLBlueDevice {
        let handle = dev.open().ok();
        let name = handle
            .as_ref()
            .and_then(|h| h.read_product_string_ascii(desc).ok());
        let serial = handle.and_then(|h| h.read_serial_number_string_ascii(desc).ok());
        device(
            format!("usb:{}:{}", dev.bus_number(), dev.address()),
            name,
            UsbDetail {
                vid: desc.vendor_id(),
                pid: desc.product_id(),
                serial_number: serial,
                interface_number: None,
                ..Default::default()
            },
        )
    }

    // Only read string descriptors for new devices. Listen to the host's USB
    // notifications even on systems without libusb hotplug callback support.
    fn arrivals(ctx: &Context, known: &mut HashSet<(u8, u8)>) -> Result<Vec<ALLBlueDevice>> {
        let mut current = HashSet::new();
        let mut devices = Vec::new();
        for dev in ctx.devices().map_err(error)?.iter() {
            let key = (dev.bus_number(), dev.address());
            if let Ok(desc) = dev.device_descriptor() {
                if !known.contains(&key) {
                    devices.push(describe(&dev, &desc));
                }
                current.insert(key);
            }
        }
        *known = current;
        Ok(devices)
    }

    impl UsbTransportBackend for LibusbBackend {
        fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
            arrivals(&Context::new().map_err(error)?, &mut HashSet::new())
        }
        fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
            let ctx = Context::new().map_err(error)?;
            let mut events = nusb::watch_devices().map_err(io_error)?;
            let mut known = HashSet::new();
            for device in arrivals(&ctx, &mut known)? {
                sink.push_device(device);
            }
            Ok(Box::new(Worker::start("libusb-hotplug", move |stop| {
                future::block_on(async {
                    while let Some(Some(_)) = until_stopped(&stop, events.next()).await {
                        match arrivals(&ctx, &mut known) {
                            Ok(devices) => {
                                for d in devices {
                                    sink.push_device(d);
                                }
                            }
                            Err(e) => {
                                sink.report_error(e);
                                break;
                            }
                        }
                    }
                })
            })?))
        }
        fn connect(
            &self,
            endpoint: &UsbEndpoint,
            sink: Arc<dyn InboundSink>,
        ) -> Result<Arc<dyn UsbConnection>> {
            let options = endpoint.clone();
            let (handle, selected, monitor) =
                claim_with_timeout(endpoint.open_timeout, move || claim(&options))?;
            let handle = Arc::new(handle);
            let reader = handle.clone();
            let zlp = endpoint.zero_length_in_policy;
            let worker = Worker::start("libusb-in", move |stop| {
                if let Some(ep) = selected.input {
                    let mut data = vec![0; 16 * 1024];
                    while !stop.is_closed() {
                        match reader.read_bulk(ep, &mut data, SLICE) {
                            Ok(0) => {
                                if !zero_length(zlp, sink.as_ref()) {
                                    break;
                                }
                            }
                            Err(rusb::Error::Timeout | rusb::Error::Interrupted) => {}
                            Ok(n) => sink.push_data(&data[..n]),
                            Err(rusb::Error::NoDevice) => {
                                crate::driver::device_removed(
                                    sink.as_ref(),
                                    error(rusb::Error::NoDevice),
                                );
                                break;
                            }
                            Err(e) => {
                                sink.report_error(error(e));
                                break;
                            }
                        }
                    }
                } else if let Some(mut watch) = monitor {
                    future::block_on(async {
                        while let Some(Some(_)) = until_stopped(&stop, watch.next()).await {
                            let attached = reader.context().devices().map(|list| {
                                let original = reader.device();
                                list.iter().any(|dev| dev == original)
                            });
                            match attached {
                                Ok(true) => continue,
                                Ok(false) => crate::driver::device_removed(
                                    sink.as_ref(),
                                    Error::disconnected(),
                                ),
                                Err(e) => sink.report_error(error(e)),
                            }
                            break;
                        }
                    });
                }
            })?;
            Ok(Arc::new(Connection {
                handle,
                output: selected.output,
                worker,
            }))
        }
    }

    fn zero_length(policy: crate::ZeroLengthInPolicy, sink: &dyn InboundSink) -> bool {
        match policy {
            crate::ZeroLengthInPolicy::Ignore => {}
            crate::ZeroLengthInPolicy::EmitEmptyPacket => sink.push_data(&[]),
            crate::ZeroLengthInPolicy::CloseStream => {
                sink.notify_state_changed(allblue_core::ConnectionState::Disconnected);
                return false;
            }
        }
        true
    }

    #[cfg(test)]
    #[test]
    fn zero_length_in_packet_or_eof() -> Result<()> {
        use allblue_core::{Channel, RawDriver};
        struct Driver;
        impl RawDriver for Driver {
            fn transport(&self) -> Option<allblue_core::Transport> {
                Some(allblue_core::Transport::Usb)
            }
            fn max_packet_size(&self) -> usize {
                64
            }
            fn is_write_ready(&self) -> bool {
                true
            }
            fn write_packet(&self, b: &[u8]) -> Result<usize> {
                Ok(b.len())
            }
            fn close(&self) -> Result<()> {
                Ok(())
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
        }
        let mut sink = None;
        let ch = Channel::open_with(Default::default(), |s| {
            sink = Some(s);
            Ok(Box::new(Driver))
        })?;
        let sink = sink.ok_or_else(Error::disconnected)?;
        let packets = ch.watch_packets();
        assert!(zero_length(
            crate::ZeroLengthInPolicy::Ignore,
            sink.as_ref()
        ));
        assert!(packets.try_next()?.is_none());
        assert!(zero_length(
            crate::ZeroLengthInPolicy::EmitEmptyPacket,
            sink.as_ref()
        ));
        assert!(packets.try_next()?.is_some_and(|p| p.data.is_empty()));
        assert!(!zero_length(
            crate::ZeroLengthInPolicy::CloseStream,
            sink.as_ref()
        ));
        assert_eq!(
            packets.try_next().err().map(|e| e.code()),
            Some(ErrorCode::Disconnected)
        );
        assert!(ch.terminal_error().is_none());
        Ok(())
    }

    type Claim = (
        DeviceHandle<Context>,
        BulkEndpoints,
        Option<nusb::hotplug::HotplugWatch>,
    );

    fn claim(endpoint: &UsbEndpoint) -> Result<Claim> {
        let ctx = Context::new().map_err(error)?;
        let mut failure = None;
        for dev in ctx.devices().map_err(error)?.iter() {
            let Ok(desc) = dev.device_descriptor() else {
                continue;
            };
            if desc.vendor_id() != endpoint.vid
                || desc.product_id() != endpoint.pid
                || !endpoint.matches_id(&format!("usb:{}:{}", dev.bus_number(), dev.address()))
            {
                continue;
            }
            let handle = match dev.open() {
                Ok(h) => h,
                Err(e) => {
                    failure = Some(error(e));
                    continue;
                }
            };
            if endpoint.serial_number.is_some() {
                let serial = handle.read_serial_number_string_ascii(&desc).ok();
                if !endpoint.matches(desc.vendor_id(), desc.product_id(), serial.as_deref()) {
                    continue;
                }
            }
            if let Some(value) = endpoint.configuration_value {
                if handle.active_configuration().map_err(error)? != value {
                    handle.set_active_configuration(value).map_err(error)?;
                }
            }
            let config = dev.active_config_descriptor().map_err(error)?;
            let selected = select_endpoints(
                endpoint,
                config
                    .interfaces()
                    .flat_map(|i| i.descriptors())
                    .map(|alt| UsbInterface {
                        number: alt.interface_number(),
                        alternate: alt.setting_number(),
                        class: alt.class_code(),
                        bulk_endpoints: alt
                            .endpoint_descriptors()
                            .filter(|ep| ep.transfer_type() == rusb::TransferType::Bulk)
                            .map(|ep| ep.address())
                            .collect(),
                    }),
            )?;
            let monitor = if selected.input.is_none() {
                Some(nusb::watch_devices().map_err(io_error)?)
            } else {
                None
            };
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            handle
                .set_auto_detach_kernel_driver(endpoint.detach_kernel_driver.unwrap_or(true))
                .map_err(error)?;
            handle.claim_interface(selected.interface).map_err(error)?;
            if selected.alternate != 0 || endpoint.alternate_setting.is_some() {
                handle
                    .set_alternate_setting(selected.interface, selected.alternate)
                    .map_err(error)?;
            }
            return Ok((handle, selected, monitor));
        }
        Err(failure.unwrap_or_else(|| Error::new(ErrorCode::NotFound, "USB device not found")))
    }

    // A successful OUT ZLP is progress only for an empty request. Retry a
    // nonempty payload after a ZLP without advancing its offset.
    fn completed_write(
        result: rusb::Result<usize>,
        empty: bool,
        expired: bool,
    ) -> Option<Result<usize>> {
        match result {
            Ok(0) if !empty && expired => Some(Err(Error::timeout())),
            Ok(0) if !empty => None,
            Err(rusb::Error::Timeout | rusb::Error::Interrupted) if !expired => None,
            other => Some(other.map_err(error)),
        }
    }

    #[cfg(test)]
    #[test]
    fn zero_length_bulk_completion() {
        assert!(matches!(completed_write(Ok(0), true, false), Some(Ok(0))));
        assert!(completed_write(Ok(0), false, false).is_none());
        assert!(matches!(completed_write(Ok(2), false, false), Some(Ok(2))));
        assert!(
            matches!(completed_write(Ok(0), false, true), Some(Err(e)) if e.code() == ErrorCode::Timeout)
        );
    }

    const SLICE: Duration = Duration::from_millis(8);
    struct Connection {
        handle: Arc<DeviceHandle<Context>>,
        output: u8,
        worker: Worker,
    }
    impl UsbConnection for Connection {
        fn max_packet_size(&self) -> usize {
            64 * 1024
        }
        fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
            let start = Instant::now();
            while !self.worker.cancellation().is_closed() {
                let result = self.handle.write_bulk(self.output, bytes, SLICE);
                if let Some(done) = completed_write(
                    result,
                    bytes.is_empty(),
                    start.elapsed() >= Duration::from_secs(5),
                ) {
                    return done;
                }
            }
            Err(Error::disconnected())
        }
        fn close(&self) -> Result<()> {
            self.worker.stop();
            Ok(())
        }
    }
}
