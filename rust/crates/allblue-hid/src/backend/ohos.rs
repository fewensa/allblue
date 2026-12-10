#[cfg(target_env = "ohos")]
pub(crate) use super::polling::discover;
use crate::device::Transport;
use crate::info::descriptor::Layout;
use crate::report_queue::Reports;
use crate::{
    ALLBlueHidDevice, ALLBlueHidInfo, HidBusType, HidError, HidErrorCode, HidReport, HidResult,
};
use allblue_pal::ohos::usb::{self, Device, Interface, Session};
use allblue_pal::ohos::{self, Error, ErrorCode, CAP_USB_INTERRUPT, COMMAND_TIMEOUT, IO_POLL};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const HID_MAX_DESCRIPTOR_SIZE: usize = 4096;

fn error(e: Error) -> HidError {
    let code = match e.code() {
        ErrorCode::InvalidArg => HidErrorCode::InvalidArg,
        ErrorCode::NotFound => HidErrorCode::NotFound,
        ErrorCode::Permission => HidErrorCode::Permission,
        ErrorCode::Timeout => HidErrorCode::Timeout,
        ErrorCode::Disconnected => HidErrorCode::Disconnected,
        ErrorCode::PacketTooBig => HidErrorCode::PacketTooBig,
        ErrorCode::Unsupported => HidErrorCode::Unsupported,
        ErrorCode::Busy => HidErrorCode::Busy,
        ErrorCode::Io => HidErrorCode::Io,
        ErrorCode::Internal => HidErrorCode::Internal,
        ErrorCode::Cancelled => HidErrorCode::Cancelled,
    };
    HidError::new(code, &e.to_string())
}

fn path(device: &Device, interface: &Interface) -> String {
    format!(
        "ohos-usb:{}:{}:{}:{}",
        interface.configuration, interface.number, interface.alternate, device.id
    )
}

pub(crate) fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    Ok(usb::devices()
        .map_err(error)?
        .iter()
        .flat_map(|device| {
            device
                .interfaces
                .iter()
                .filter(|i| i.class == 3)
                .map(|interface| {
                    let path = path(device, interface);
                    ALLBlueHidInfo {
                        id: path.clone(),
                        path,
                        vid: device.vid,
                        pid: device.pid,
                        release_number: device.release_number,
                        bus_type: HidBusType::Usb,
                        product: device.name.clone(),
                        serial_number: device.serial_number.clone(),
                        manufacturer: device.manufacturer.clone(),
                        ..ALLBlueHidInfo::default()
                    }
                })
        })
        .collect())
}

pub(crate) fn open(
    info: &ALLBlueHidInfo,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    let devices = usb::devices().map_err(error)?;
    let (device, interface) = devices
        .iter()
        .find_map(|device| {
            device
                .interfaces
                .iter()
                .find(|i| i.class == 3 && path(device, i) == info.path)
                .map(|i| (device, i))
        })
        .ok_or_else(|| HidError::new(HidErrorCode::NotFound, "OHOS HID interface not found"))?;
    let interrupt = ohos::host()
        .and_then(|host| host.capabilities())
        .map_err(error)?
        & CAP_USB_INTERRUPT
        != 0;
    let deadline = usb::deadline(COMMAND_TIMEOUT).map_err(error)?;
    let configuration = (interface.configuration != 1).then_some(interface.configuration);
    let session = Arc::new(Session::open(&device.id, configuration, deadline).map_err(error)?);
    session
        .claim(interface, deadline)
        .inspect_err(|e| *transient = e.code() == ErrorCode::Busy)
        .map_err(error)?;

    let number = interface.number;
    let mut descriptor = vec![0; HID_MAX_DESCRIPTOR_SIZE];
    let len = session
        .control(
            0x81,
            6,
            0x2200,
            number.into(),
            &mut descriptor,
            COMMAND_TIMEOUT,
        )
        .map_err(error)?;
    let layout = Layout::parse(&descriptor[..len])?;
    let input = interface
        .endpoints
        .iter()
        .find(|ep| ep.kind == 3 && ep.address & 0x80 != 0);
    let output = interface
        .endpoints
        .iter()
        .find(|ep| ep.kind == 3 && ep.address & 0x80 == 0);
    let io = Arc::new(HidUsb {
        session,
        number,
        output: output.filter(|_| interrupt).map(|ep| ep.address),
        numbered: layout.numbered,
    });
    if !layout.input_sizes.is_empty() {
        let endpoint = input
            .filter(|ep| interrupt && ep.max_packet_size != 0)
            .map(|ep| {
                let len = layout.max_bytes[0].saturating_add(usize::from(layout.numbered));
                (
                    ep.address,
                    len.div_ceil(ep.max_packet_size)
                        .saturating_mul(ep.max_packet_size),
                )
            });
        let active = io.clone();
        let destination = reports.clone();
        std::thread::Builder::new()
            .name("ohos-hid-input".into())
            .spawn(move || receive(&active, endpoint, &layout.input_sizes, &destination))?;
    }
    Ok(ALLBlueHidDevice::new(reports, io))
}

fn receive(io: &HidUsb, mut input: Option<(u8, usize)>, sizes: &[(u8, usize)], reports: &Reports) {
    let mut previous = BTreeMap::new();
    while io.session.is_live() {
        if let Some((ep, len)) = input {
            match io.session.read(ep, true, len).map_err(error) {
                Ok(data) => publish(io.numbered, &data, reports),
                Err(e) if e.code == HidErrorCode::Timeout => {}
                Err(e) if e.code == HidErrorCode::Unsupported => input = None,
                Err(e) => {
                    reports.close(e);
                    break;
                }
            }
        } else {
            // GET_REPORT returns the current value. Report changes once per ID.
            for &(id, len) in sizes {
                match io.get_report(1, id, len, IO_POLL) {
                    Ok(data) => {
                        if previous.get(&id) != Some(&data) {
                            reports.publish(HidReport {
                                report_id: id,
                                payload: Arc::from(data.as_slice()),
                            });
                            previous.insert(id, data);
                        }
                    }
                    Err(e) if e.code == HidErrorCode::Timeout => {}
                    Err(e) => {
                        reports.close(e);
                        let _ = io.session.close();
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let _ = io.session.close();
}

fn publish(numbered: bool, bytes: &[u8], reports: &Reports) {
    if bytes.is_empty() {
        return;
    }
    let (report_id, payload) = if numbered {
        (bytes[0], &bytes[1..])
    } else {
        (0, bytes)
    };
    reports.publish(HidReport {
        report_id,
        payload: Arc::from(payload),
    });
}

struct HidUsb {
    session: Arc<Session>,
    number: u8,
    output: Option<u8>,
    numbered: bool,
}

impl HidUsb {
    fn length(&self, id: u8, len: usize) -> HidResult<usize> {
        if self.numbered != (id != 0) {
            return Err(HidError::new(
                HidErrorCode::InvalidArg,
                "Unexpected report ID",
            ));
        }
        let len = len.saturating_add(usize::from(self.numbered));
        if len > usize::from(u16::MAX) {
            return Err(HidError::new(
                HidErrorCode::PacketTooBig,
                "USB HID report too large",
            ));
        }
        Ok(len)
    }

    fn send(&self, kind: u8, id: u8, data: &[u8]) -> HidResult<()> {
        let len = self.length(id, data.len())?;
        let mut bytes = super::framing::numbered(id, data);
        let sent = match (kind, self.output) {
            (2, Some(ep)) => match self.session.write(ep, true, &bytes) {
                Err(e) if e.code() == ErrorCode::Unsupported => {
                    self.control_out(kind, id, &mut bytes)?
                }
                result => result.map_err(error)?,
            },
            _ => self.control_out(kind, id, &mut bytes)?,
        };
        if sent != len {
            return Err(HidError::new(
                HidErrorCode::Io,
                "Short OHOS HID report write",
            ));
        }
        Ok(())
    }

    fn control_out(&self, kind: u8, id: u8, bytes: &mut [u8]) -> HidResult<usize> {
        self.session
            .control(
                0x21,
                9,
                u16::from_be_bytes([kind, id]),
                self.number.into(),
                bytes,
                COMMAND_TIMEOUT,
            )
            .map_err(error)
    }

    fn get_report(&self, kind: u8, id: u8, len: usize, timeout: Duration) -> HidResult<Vec<u8>> {
        let mut bytes = vec![0; self.length(id, len)?];
        let count = self
            .session
            .control(
                0xa1,
                1,
                u16::from_be_bytes([kind, id]),
                self.number.into(),
                &mut bytes,
                timeout,
            )
            .map_err(error)?;
        bytes.truncate(count);
        if self.numbered {
            if bytes.first() != Some(&id) {
                return Err(HidError::new(
                    HidErrorCode::Io,
                    "Unexpected OHOS HID report ID",
                ));
            }
            bytes.remove(0);
        }
        Ok(bytes)
    }
}

impl Transport for HidUsb {
    fn output_capabilities(&self) -> crate::HidOutputCapabilities {
        crate::HidOutputCapabilities {
            confirmation: crate::HidWriteConfirmation::OsAccepted,
            observes_submission: false,
        }
    }

    fn cancel(&self) {
        let _ = self.session.close();
    }

    fn output(&self, id: u8, bytes: &[u8]) -> HidResult<usize> {
        self.send(2, id, bytes)?;
        Ok(bytes.len())
    }

    fn send_feature(&self, id: u8, bytes: &[u8]) -> HidResult<()> {
        self.send(3, id, bytes)
    }

    fn get_feature(&self, id: u8, bytes: &mut [u8]) -> HidResult<usize> {
        let reply = self.get_report(3, id, bytes.len(), COMMAND_TIMEOUT)?;
        bytes[..reply.len()].copy_from_slice(&reply);
        Ok(reply.len())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
