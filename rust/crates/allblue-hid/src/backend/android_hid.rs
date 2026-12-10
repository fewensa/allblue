//! USB HID transport for a permission-granted Android USB connection.
pub(crate) use super::polling::discover;
use crate::device::Transport;
use crate::info::descriptor::Layout;
use crate::report_queue::{Reports, CAPACITY};
use crate::{ALLBlueHidDevice, HidError, HidErrorCode, HidReport, HidResult};
use crate::{ALLBlueHidInfo, HidBusType};
use allblue_pal::unix::BorrowedDeviceFd;
use futures_lite::future::{block_on, or};
use nusb::transfer::{
    Control, ControlType, Direction, EndpointType, Recipient, RequestBuffer, TransferError,
};
use nusb::{Device, Interface};
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(5);

fn transfer_error(e: TransferError) -> HidError {
    if e == TransferError::Disconnected {
        HidError::disconnected()
    } else {
        io::Error::from(e).into()
    }
}

fn descriptor_error() -> HidError {
    HidError::new(HidErrorCode::InvalidArg, "Invalid HID descriptor")
}

struct Android {
    iface: Interface,
    number: u8,
    out_ep: Option<u8>,
    numbered: bool,
    shutdown: async_channel::Sender<()>,
    stopped: async_channel::Receiver<()>,
    reader: Option<JoinHandle<()>>,
}
impl Drop for Android {
    fn drop(&mut self) {
        self.shutdown.close();
        if let Some(reader) = self.reader.take() {
            if reader.thread().id() != thread::current().id() {
                let _ = reader.join();
            }
        }
    }
}

fn reader(
    iface: Interface,
    endpoint: u8,
    packet: usize,
    numbered: bool,
    reports: Arc<Reports>,
    stop: async_channel::Receiver<()>,
) {
    block_on(or(
        async {
            loop {
                let completion = iface
                    .interrupt_in(endpoint, RequestBuffer::new(packet))
                    .await;
                let bytes = match completion.into_result() {
                    Ok(data) => data,
                    Err(err) => {
                        reports.close(transfer_error(err));
                        break;
                    }
                };
                let (id, payload) = if numbered {
                    let Some((&id, payload)) = bytes.split_first() else {
                        continue;
                    };
                    (id, payload)
                } else {
                    (0, bytes.as_slice())
                };
                reports.publish(HidReport {
                    report_id: id,
                    payload: Arc::from(payload),
                });
            }
        },
        async {
            let _ = stop.recv().await;
        },
    ))
}

/// Duplicate the host's granted descriptor and claim its selected HID interface.
/// The host retains its original descriptor.
pub fn open_fd(fd: BorrowedFd<'_>, number: u8) -> HidResult<ALLBlueHidDevice> {
    open_fd_classified(fd, number, &mut false)
}

pub(crate) fn open_fd_classified(
    fd: BorrowedFd<'_>,
    number: u8,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    let borrowed = BorrowedDeviceFd::borrow(fd);
    let device = Device::from_fd(borrowed.as_fd().try_clone_to_owned()?)?;
    open_interface(device, number, Reports::new(CAPACITY), transient)
}

fn open_interface(
    device: Device,
    number: u8,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    let config = device.active_configuration().map_err(io::Error::other)?;
    let alt = config
        .interface_alt_settings()
        .find(|i| i.interface_number() == number && i.alternate_setting() == 0 && i.class() == 3)
        .ok_or_else(|| HidError::new(HidErrorCode::NotFound, "USB HID interface not found"))?;
    let hid = alt
        .descriptors()
        .find(|d| d.descriptor_type() == 0x21)
        .ok_or_else(descriptor_error)?;
    let length = hid
        .get(6..)
        .ok_or_else(descriptor_error)?
        .chunks_exact(3)
        .find(|d| d[0] == 0x22)
        .map(|d| u16::from_le_bytes([d[1], d[2]]))
        .filter(|n| *n > 0)
        .ok_or_else(descriptor_error)?;
    let interrupt = || {
        alt.endpoints()
            .filter(|ep| ep.transfer_type() == EndpointType::Interrupt)
    };
    let input = interrupt().find(|ep| ep.direction() == Direction::In);
    let out_ep = interrupt()
        .find(|ep| ep.direction() == Direction::Out)
        .map(|ep| ep.address());
    let iface = device.claim_interface(number).inspect_err(|err| {
        *transient = err.kind() == io::ErrorKind::ResourceBusy;
    })?;
    let mut descriptor = vec![0; usize::from(length)];
    let n = iface
        .control_in_blocking(
            Control {
                control_type: ControlType::Standard,
                recipient: Recipient::Interface,
                request: 6,
                value: 0x2200,
                index: number.into(),
            },
            &mut descriptor,
            TIMEOUT,
        )
        .map_err(transfer_error)?;
    if n != descriptor.len() {
        return Err(descriptor_error());
    }
    let layout = Layout::parse(&descriptor)?;
    let numbered = layout.numbered;
    let (shutdown, stop) = async_channel::bounded(1);
    let stopped = stop.clone();
    let reader = if let Some(ep) = input {
        let address = ep.address();
        let packet = ep.max_packet_size();
        if packet == 0 {
            return Err(descriptor_error());
        }
        let packet = (layout.max_bytes[0] + usize::from(numbered))
            .max(1)
            .div_ceil(packet)
            * packet;
        let iface = iface.clone();
        let reports = reports.clone();
        Some(
            thread::Builder::new()
                .name("hid-usb-input".into())
                .spawn(move || reader(iface, address, packet, numbered, reports, stop))?,
        )
    } else {
        None
    };
    Ok(ALLBlueHidDevice::new(
        reports,
        Arc::new(Android {
            iface,
            number,
            out_ep,
            numbered,
            stopped,
            shutdown,
            reader,
        }),
    ))
}

impl Android {
    fn checked_len(&self, id: u8, len: usize) -> HidResult<usize> {
        if self.numbered != (id != 0) {
            return Err(HidError::new(
                HidErrorCode::InvalidArg,
                "Unexpected report ID",
            ));
        }
        let total = len.saturating_add(usize::from(self.numbered));
        if total > usize::from(u16::MAX) {
            return Err(HidError::new(
                HidErrorCode::PacketTooBig,
                "USB report too large",
            ));
        }
        Ok(total)
    }
    fn request(&self, request: u8, kind: u8, id: u8) -> Control {
        Control {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request,
            value: u16::from_be_bytes([kind, id]),
            index: self.number.into(),
        }
    }
    fn send(&self, kind: u8, id: u8, data: &[u8]) -> HidResult<()> {
        let len = self.checked_len(id, data.len())?;
        let raw = super::framing::numbered(id, data);
        let sent = match (kind, self.out_ep) {
            (2, Some(ep)) => block_on(or(
                async {
                    Ok(self
                        .iface
                        .interrupt_out(ep, raw)
                        .await
                        .into_result()
                        .map_err(transfer_error)?
                        .actual_length())
                },
                async {
                    let _ = self.stopped.recv().await;
                    Err(HidError::disconnected())
                },
            ))?,
            _ => self
                .iface
                .control_out_blocking(self.request(9, kind, id), &raw, TIMEOUT)
                .map_err(transfer_error)?,
        };
        if sent != len {
            return Err(HidError::new(HidErrorCode::Io, "Short USB report write"));
        }
        Ok(())
    }
}
impl Transport for Android {
    fn output_capabilities(&self) -> crate::HidOutputCapabilities {
        crate::HidOutputCapabilities {
            confirmation: crate::HidWriteConfirmation::OsAccepted,
            observes_submission: false,
        }
    }

    fn cancel(&self) {
        self.shutdown.close();
    }
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        self.send(2, id, data)?;
        Ok(data.len())
    }
    fn output_tracked(
        &self,
        id: u8,
        data: &[u8],
        op: &mut crate::HidOutputControl<'_>,
    ) -> HidResult<usize> {
        let len = self.checked_len(id, data.len())?;
        let Some(ep) = self.out_ep else {
            // The blocking control transfer has its own bounded timeout and no per-call cancel handle.
            op.attempting()?;
            return self.output(id, data);
        };
        let mut queue = self.iface.interrupt_out_queue(ep);
        op.attempting()?;
        queue.submit(super::framing::numbered(id, data));
        let result = block_on(or(async { Some(queue.next_complete().await) }, async {
            or(
                async {
                    let _ = self.stopped.recv().await;
                },
                op.wait_cancelled(),
            )
            .await;
            None
        }));
        let completion = match result {
            Some(done) => done,
            None => {
                queue.cancel_all();
                block_on(queue.next_complete())
            }
        };
        let sent = completion.data.actual_length();
        let confirmed = sent
            .saturating_sub(usize::from(self.numbered))
            .min(data.len());
        op.confirm_prefix(confirmed);
        completion.status.map_err(transfer_error)?;
        if sent != len {
            return Err(HidError::new(HidErrorCode::Io, "Short USB output report"));
        }
        Ok(confirmed)
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        self.send(3, id, data)
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        let mut raw = vec![0; self.checked_len(id, buf.len())?];
        let n = self
            .iface
            .control_in_blocking(self.request(1, 3, id), &mut raw, TIMEOUT)
            .map_err(transfer_error)?;
        let payload = if self.numbered {
            if n == 0 || raw[0] != id {
                return Err(HidError::new(
                    HidErrorCode::Io,
                    "Unexpected feature report ID",
                ));
            }
            &raw[1..n]
        } else {
            &raw[..n]
        };
        buf[..payload.len()].copy_from_slice(payload);
        Ok(payload.len())
    }
}

fn path(device: &nusb::DeviceInfo, interface: u8) -> String {
    format!(
        "usb:{}:{}/{}",
        device.bus_number(),
        device.device_address(),
        interface
    )
}
pub(crate) fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    let mut list = Vec::new();
    for device in nusb::list_devices()? {
        for iface in device.interfaces().filter(|i| i.class() == 3) {
            let path = path(&device, iface.interface_number());
            let mut info = ALLBlueHidInfo {
                id: path.clone(),
                path,
                vid: device.vendor_id(),
                pid: device.product_id(),
                release_number: device.device_version(),
                bus_type: HidBusType::Usb,
                manufacturer: device.manufacturer_string().map(str::to_owned),
                product: device.product_string().map(str::to_owned),
                serial_number: device.serial_number().map(str::to_owned),
                ..ALLBlueHidInfo::default()
            };
            info.sanitize_metadata();
            list.push(info);
        }
    }
    Ok(list)
}
pub(crate) fn open(
    info: &ALLBlueHidInfo,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    for device in nusb::list_devices()? {
        for iface in device.interfaces().filter(|i| i.class() == 3) {
            let number = iface.interface_number();
            if path(&device, number) == info.path {
                return open_interface(device.open()?, number, reports, transient);
            }
        }
    }
    Err(HidError::new(
        HidErrorCode::NotFound,
        "USB HID interface disappeared",
    ))
}
