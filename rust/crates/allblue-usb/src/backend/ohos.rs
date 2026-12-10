use crate::config::{select_endpoints, UsbInterface};
use crate::{UsbConnection, UsbEndpoint, UsbTransportBackend, ZeroLengthInPolicy};
use allblue_core::ohos;
use allblue_core::{
    ALLBlueDevice, DisconnectKind, DisconnectReason, DiscoveryBackend, DiscoverySink, Error,
    ErrorCode, InboundSink, Result, UsbDetail, UsbInterfaceDescriptor,
};
pub use allblue_pal::ohos::usb::right;
use allblue_pal::ohos::usb::{
    deadline, devices, devices_with_timeout, remaining, Device, Interface, Session,
};
use std::sync::Arc;
use std::time::Duration;

fn bulk(interface: &Interface) -> UsbInterface {
    UsbInterface {
        number: interface.number,
        alternate: interface.alternate,
        class: interface.class,
        bulk_endpoints: interface
            .endpoints
            .iter()
            .filter(|ep| ep.kind == 2)
            .map(|ep| ep.address)
            .collect(),
    }
}
fn select(ep: &UsbEndpoint, timeout: Duration) -> Result<Device> {
    let mut matches = devices_with_timeout(timeout)?.into_iter().filter(|d| {
        (ep.vid == 0 || ep.vid == d.vid)
            && (ep.pid == 0 || ep.pid == d.pid)
            && ep.device_id.as_ref().is_none_or(|id| id == &d.id)
            && ep
                .serial_number
                .as_ref()
                .is_none_or(|s| Some(s) == d.serial_number.as_ref())
    });
    let device = matches
        .next()
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "OHOS USB device unavailable"))?;
    if matches.next().is_some() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "USB selector matches multiple devices",
        ));
    }
    Ok(device)
}

pub struct OhosUsbBackend;

impl UsbTransportBackend for OhosUsbBackend {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
        Ok(devices()?
            .into_iter()
            .map(|d| {
                crate::discovery::device(
                    d.id,
                    d.name,
                    UsbDetail {
                        vid: d.vid,
                        pid: d.pid,
                        serial_number: d.serial_number,
                        interfaces: d
                            .interfaces
                            .iter()
                            .map(|i| UsbInterfaceDescriptor {
                                number: i.number,
                                alternate_setting: i.alternate,
                                class_code: i.class,
                                subclass_code: i.subclass,
                                protocol_code: i.protocol,
                                endpoint_count: i.endpoints.len().min(255) as u8,
                            })
                            .collect(),
                        ..UsbDetail::default()
                    },
                )
            })
            .collect())
    }

    fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        ohos::watch_devices(|| OhosUsbBackend.devices(), sink)
    }

    fn connect(
        &self,
        ep: &UsbEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn UsbConnection>> {
        if ep.android_fd.is_some() || ep.detach_kernel_driver == Some(true) {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "OHOS USB requires a host handle without kernel detachment",
            ));
        }
        let deadline = deadline(ep.open_timeout)?;
        let device = select(ep, remaining(deadline)?)?;
        let candidates = device.interfaces.iter().filter(|i| {
            ep.configuration_value
                .is_none_or(|value| i.configuration == value)
        });
        let endpoints = select_endpoints(ep, candidates.clone().map(bulk))?;
        let interface = candidates
            .into_iter()
            .find(|i| {
                i.number == endpoints.interface
                    && i.alternate == endpoints.alternate
                    && bulk(i).bulk_endpoints.contains(&endpoints.output)
                    && endpoints
                        .input
                        .is_none_or(|ep| bulk(i).bulk_endpoints.contains(&ep))
            })
            .ok_or_else(|| ohos::invalid_reply("selected interface vanished"))?;
        let configuration = ep
            .configuration_value
            .or_else(|| (interface.configuration != 1).then_some(interface.configuration));
        let session = Arc::new(Session::open(&device.id, configuration, deadline)?);
        session.claim(interface, deadline)?;
        if let Some(input) = endpoints.input {
            let active = session.clone();
            let zlp = ep.zero_length_in_policy;
            allblue_core::spawn_worker(
                Some("ohos-usb-read"),
                Box::new(move || {
                    while active.is_live() {
                        match active.read(input, false, 16 * 1024) {
                            Ok(data)
                                if !data.is_empty()
                                    || zlp == ZeroLengthInPolicy::EmitEmptyPacket =>
                            {
                                if active.is_live() {
                                    sink.push_data(&data);
                                }
                            }
                            Ok(_) if zlp == ZeroLengthInPolicy::CloseStream => {
                                sink.disconnect(DisconnectReason::new(DisconnectKind::PeerClosed));
                                break;
                            }
                            Ok(_) => {}
                            Err(e) if e.code() == ErrorCode::Timeout => {}
                            Err(e) => {
                                if active.is_live() {
                                    let kind = if e.code() == ErrorCode::Disconnected {
                                        DisconnectKind::DeviceRemoved
                                    } else {
                                        DisconnectKind::TransportError
                                    };
                                    sink.disconnect(
                                        DisconnectReason::new(kind).with_error(e.into()),
                                    );
                                }
                                break;
                            }
                        }
                    }
                    let _ = active.close();
                }),
            )
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        }
        Ok(Arc::new(Connection {
            session,
            output: endpoints.output,
        }))
    }
}

struct Connection {
    session: Arc<Session>,
    output: u8,
}

impl UsbConnection for Connection {
    fn max_packet_size(&self) -> usize {
        16 * 1024
    }

    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.session
            .write(self.output, false, bytes)
            .map_err(Into::into)
    }

    fn close(&self) -> Result<()> {
        self.session.close().map_err(Into::into)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.session.close();
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
