#![forbid(unsafe_code)]

use crate::{UsbBackend, UsbEndpoint};
use allblue_core::{ALLBlueDevice, Error, ErrorCode, Result};
use std::time::Instant;

#[derive(Clone, Copy)]
pub(super) enum Binding {
    Serial,
    Present,
    Absent,
}

fn probe<T>(
    endpoint: &UsbEndpoint,
    libusb: bool,
    mut connect: impl FnMut(UsbBackend, &UsbEndpoint) -> Result<T>,
    binding: impl FnOnce() -> Option<Binding>,
) -> Result<T> {
    let start = Instant::now();
    let mut options = endpoint.clone();
    let mut failures = Vec::new();
    for (backend, name) in [
        (UsbBackend::UsbPrint, "UsbPrint"),
        (UsbBackend::WinUsb, "WinUSB"),
        (UsbBackend::Libusb, "libusb"),
    ] {
        if backend == UsbBackend::Libusb && !libusb {
            break;
        }
        options.open_timeout = endpoint.open_timeout.saturating_sub(start.elapsed());
        match connect(backend, &options) {
            Ok(connection) => return Ok(connection),
            Err(error) => failures.push((name, error)),
        }
    }

    let details = failures
        .iter()
        .map(|(name, err)| format!("{name}: {err}"))
        .collect::<Vec<_>>()
        .join("; ");
    let status = binding();
    let (code, hint) = if matches!(status, Some(Binding::Serial)) {
        (
            ErrorCode::Unsupported,
            "Device is bound to usbser.sys virtual COM port; open via SerialEndpoint instead",
        )
    } else if failures
        .iter()
        .any(|(_, e)| e.code() == ErrorCode::Permission)
    {
        (
            ErrorCode::Permission,
            "USB access denied; check device permissions",
        )
    } else if matches!(status, Some(Binding::Absent)) {
        (
            ErrorCode::NotFound,
            "USB device is not present; check its connection",
        )
    } else {
        let code = failures
            .iter()
            .map(|(_, e)| e.code())
            .find(|c| *c != ErrorCode::NotFound)
            .unwrap_or(if matches!(status, Some(Binding::Present)) {
                ErrorCode::Unsupported
            } else {
                ErrorCode::NotFound
            });
        (code, "No USB backend could open the selected interface")
    };
    Err(Error::new(code, format!("{hint}. {details}")))
}

fn merge_snapshot(
    printers: impl IntoIterator<Item = (String, ALLBlueDevice)>,
    native: impl IntoIterator<Item = ALLBlueDevice>,
) -> Vec<ALLBlueDevice> {
    use std::collections::HashSet;
    let mut physical = HashSet::new();
    let mut seen = HashSet::new();
    let mut devices = Vec::new();
    for (parent, device) in printers {
        physical.insert(parent);
        if seen.insert(device.id.clone()) {
            devices.push(device);
        }
    }
    devices.extend(
        native
            .into_iter()
            .filter(|d| !physical.contains(&d.id) && seen.insert(d.id.clone())),
    );
    devices
}

#[cfg(windows)]
pub(super) use platform::watch;
#[cfg(windows)]
pub use platform::WindowsAutoBackend;

#[cfg(windows)]
mod platform {
    use super::*;
    use crate::{
        backend::{
            windows_usbprint::{binding, printers, WindowsUsbPrintDriver},
            LibusbBackend, NativeUsbBackend,
        },
        discovery::device,
        driver::desktop::io_error,
        UsbConnection, UsbDetail, UsbTransportBackend,
    };
    use allblue_core::{ALLBlueDevice, DiscoveryBackend, DiscoverySink, InboundSink};
    use std::sync::Arc;

    pub(crate) fn watch(
        sink: Arc<dyn DiscoverySink>,
        native: bool,
        snapshot: fn() -> Result<Vec<ALLBlueDevice>>,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        use crate::backend::windows_usbprint::Registration;
        use crate::driver::desktop::{until_stopped, Worker};
        use futures_lite::future;
        use std::collections::HashMap;

        let (sender, changed) = async_channel::bounded(1);
        let printer = Registration::new(sender.clone(), true)?;
        let native = native
            .then(|| Registration::new(sender, false))
            .transpose()?;
        let mut known = HashMap::new();
        let callback = sink.clone();
        let refresh = move |known: &mut HashMap<String, ALLBlueDevice>| -> Result<()> {
            let mut next = HashMap::new();
            for device in snapshot()? {
                if known.get(&device.id) != Some(&device) {
                    callback.push_device(device.clone());
                }
                next.insert(device.id.clone(), device);
            }
            *known = next;
            Ok(())
        };
        refresh(&mut known)?;
        let worker = Worker::start("usb-pnp", move |stop| {
            let _registrations = (printer, native);
            future::block_on(async {
                while let Some(Ok(())) = until_stopped(&stop, changed.recv()).await {
                    if let Err(err) = refresh(&mut known) {
                        sink.report_error(err);
                    }
                }
            });
        })?;
        Ok(Box::new(worker))
    }

    pub struct WindowsAutoBackend;

    impl UsbTransportBackend for WindowsAutoBackend {
        fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
            let printers = printers()?.into_iter().map(|p| (p.physical_id, p.device));
            let native = nusb::list_devices().map_err(io_error)?.map(|info| {
                device(
                    info.instance_id().to_string_lossy().to_ascii_uppercase(),
                    info.product_string().map(str::to_owned),
                    UsbDetail {
                        vid: info.vendor_id(),
                        pid: info.product_id(),
                        serial_number: info.serial_number().map(str::to_owned),
                        interface_number: None,
                        ..Default::default()
                    },
                )
            });
            Ok(merge_snapshot(printers, native))
        }

        fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
            watch(sink, true, || WindowsAutoBackend.devices())
        }

        fn connect(
            &self,
            endpoint: &UsbEndpoint,
            sink: Arc<dyn InboundSink>,
        ) -> Result<Arc<dyn UsbConnection>> {
            probe(
                endpoint,
                cfg!(feature = "libusb"),
                |engine, options| {
                    let backend: &dyn UsbTransportBackend = match engine {
                        UsbBackend::UsbPrint => &WindowsUsbPrintDriver,
                        UsbBackend::WinUsb => &NativeUsbBackend,
                        UsbBackend::Libusb => &LibusbBackend,
                        UsbBackend::Auto => unreachable!(),
                    };
                    backend.connect(options, sink.clone())
                },
                || binding(endpoint),
            )
        }
    }
}

#[cfg(test)]
#[path = "../../tests/windows/probes.rs"]
mod tests;
