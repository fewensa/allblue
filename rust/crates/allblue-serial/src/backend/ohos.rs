use super::usb_chips::{CdcAcm, Ch340, Cp210x, Ftdi, UsbControl, UsbSerialChip};
use crate::driver::{start_reader, Duplex};
use crate::{InputLine, OutputLine, SerialBackend, SerialEndpoint, SerialPortIo};
use allblue_core::ohos::{self, Handle, Op, Request, CAP_NATIVE_SERIAL, CAP_USB, COMMAND_TIMEOUT};
use allblue_core::{
    ALLBlueDevice, DeviceDetail, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink,
    Result, SerialDetail, Transport,
};
use allblue_pal::ohos::usb::{self, Session};
use std::sync::{Arc, Mutex};

const NATIVE_PREFIX: &str = "ohos-serial:";
const USB_PREFIX: &str = "ohos-usb-serial:";

pub struct OhosSerialBackend;

fn serial_device(
    path: String,
    name: Option<String>,
    vid: Option<u16>,
    pid: Option<u16>,
    serial_number: Option<String>,
) -> ALLBlueDevice {
    ALLBlueDevice {
        id: path.clone(),
        name,
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(SerialDetail {
            path,
            vid,
            pid,
            serial_number,
        }),
    }
}

fn vendor_chip(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x0403, 0x6001 | 0x6010 | 0x6014 | 0x6015) | (0x10c4, _) | (0x1a86, 0x7523 | 0x5523)
    )
}

fn serial_interface(
    device: &usb::Device,
) -> Option<(&usb::Interface, &usb::Endpoint, &usb::Endpoint)> {
    device
        .interfaces
        .iter()
        .filter_map(|interface| {
            let rank = match interface.class {
                0xff if vendor_chip(device.vid, device.pid) => 0,
                0x0a => 1,
                _ => return None,
            };
            let input = interface
                .endpoints
                .iter()
                .find(|ep| ep.kind == 2 && ep.address & 0x80 != 0 && ep.max_packet_size > 0)?;
            let output = interface
                .endpoints
                .iter()
                .find(|ep| ep.kind == 2 && ep.address & 0x80 == 0)?;
            Some((rank, interface, input, output))
        })
        .min_by_key(|(rank, interface, _, _)| {
            (
                *rank,
                interface.configuration,
                interface.number,
                interface.alternate,
            )
        })
        .map(|(_, interface, input, output)| (interface, input, output))
}

impl SerialBackend for OhosSerialBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        let host = ohos::host()?;
        let caps = host.capabilities()?;
        let mut devices = Vec::new();
        if caps & CAP_NATIVE_SERIAL != 0 {
            let native = host.call(
                Op::SerialList,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?;
            let data = native.json()?;
            for v in ohos::records(&data)? {
                devices.push(serial_device(
                    format!("{NATIVE_PREFIX}{}", ohos::identifier(v)?),
                    ohos::device_text(&v["name"]),
                    ohos::number(&v["vid"]),
                    ohos::number(&v["pid"]),
                    ohos::device_text(&v["serial_number"]),
                ));
            }
        }
        if caps & CAP_USB != 0 {
            for device in usb::devices()?
                .into_iter()
                .filter(|d| serial_interface(d).is_some())
            {
                devices.push(serial_device(
                    format!("{USB_PREFIX}{}", device.id),
                    device.name,
                    Some(device.vid),
                    Some(device.pid),
                    device.serial_number,
                ));
            }
        }
        Ok(devices)
    }

    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        ohos::watch_devices(|| OhosSerialBackend.list_ports(), sink)
    }

    fn open_port(
        &self,
        cfg: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialPortIo>> {
        open_port(cfg, sink, COMMAND_TIMEOUT)
    }
}

struct BoundedBackend(std::time::Duration);

impl SerialBackend for BoundedBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        OhosSerialBackend.list_ports()
    }

    fn watch_ports(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        OhosSerialBackend.watch_ports(sink)
    }

    fn open_port(
        &self,
        cfg: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialPortIo>> {
        open_port(cfg, sink, self.0)
    }
}

pub fn open(
    cfg: SerialEndpoint,
    budget: Option<std::time::Duration>,
) -> Result<allblue_core::Channel> {
    let timeout = budget.map_or(COMMAND_TIMEOUT, |d| d.min(COMMAND_TIMEOUT));
    crate::SerialChannelDriver::open(&BoundedBackend(timeout), cfg)
}

fn open_port(
    cfg: &SerialEndpoint,
    sink: Arc<dyn InboundSink>,
    timeout: std::time::Duration,
) -> Result<Arc<dyn SerialPortIo>> {
    if cfg.android_fd.is_some() {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "OHOS serial requires a host handle",
        ));
    }
    let deadline = usb::deadline(timeout)?;
    let host = ohos::host()?;
    let caps = host
        .call(
            Op::Probe,
            Request {
                timeout: usb::remaining(deadline)?,
                ..Request::default()
            },
        )?
        .value;
    let native_id = cfg.path.strip_prefix(NATIVE_PREFIX);
    let usb_id = cfg.path.strip_prefix(USB_PREFIX);
    if native_id.is_some() && caps & CAP_NATIVE_SERIAL == 0 {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Native OHOS serial is unavailable",
        ));
    }
    if caps & CAP_NATIVE_SERIAL != 0 && usb_id.is_none() && !cfg.path.is_empty() {
        match host.open(
            Op::SerialOpen,
            Request {
                text: native_id.unwrap_or(&cfg.path),
                timeout: usb::remaining(deadline)?,
                arg0: cfg.baud_rate,
                arg1: cfg.data_bits as u32,
                arg2: cfg.parity as u32,
                arg3: cfg.stop_bits as u64,
                flags: cfg.flow_control as u32,
                ..Request::default()
            },
        ) {
            Ok(handle) => return start_reader(Arc::new(NativePort(handle)), sink),
            Err(e)
                if native_id.is_none()
                    && matches!(
                        ErrorCode::from(e.code()),
                        ErrorCode::NotFound | ErrorCode::Unsupported
                    ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    if caps & CAP_USB == 0 {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "OHOS USB serial is unavailable",
        ));
    }
    let device = select_usb(cfg, usb_id.unwrap_or(&cfg.path), usb::remaining(deadline)?)?;
    start_reader(Arc::new(UsbPort::open(&device, cfg, deadline)?), sink)
}

struct NativePort(Handle);

impl NativePort {
    fn control(&self, arg0: u32, arg1: u32) -> Result<bool> {
        Ok(self
            .0
            .call(
                Op::SerialControl,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    arg0,
                    arg1,
                    ..Request::default()
                },
            )?
            .value
            != 0)
    }
}

impl Duplex for NativePort {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        loop {
            match self.0.read(Op::SerialRead, bytes) {
                Err(e) if e.code() == ErrorCode::Timeout => continue,
                result => return result.map_err(Into::into),
            }
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<usize> {
        self.0.write(Op::SerialWrite, bytes).map_err(Into::into)
    }

    fn cancel(&self) -> Result<()> {
        self.0.close().map_err(Into::into)
    }

    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        self.control(
            match line {
                OutputLine::Dtr => 2,
                OutputLine::Rts => 3,
            },
            enabled.into(),
        )
        .map(drop)
    }

    fn line(&self, line: InputLine) -> Result<bool> {
        self.control(
            match line {
                InputLine::Cts => 4,
                InputLine::Dsr => 5,
                InputLine::Dcd => 6,
                InputLine::Ri => 7,
            },
            0,
        )
    }

    fn send_break(&self) -> Result<()> {
        self.control(1, 0).map(drop)
    }

    fn flush(&self) -> Result<()> {
        self.control(0, 0).map(drop)
    }
}

struct Chip {
    driver: Box<dyn UsbSerialChip>,
    lines: (bool, bool),
}

struct UsbPort {
    session: Session,
    input: u8,
    output: u8,
    packet_size: usize,
    chip: Mutex<Chip>,
}

struct Control<'a>(&'a Session, Option<std::time::Instant>);

impl UsbControl for Control<'_> {
    fn transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<()> {
        let timeout = self.1.map_or(Ok(COMMAND_TIMEOUT), usb::remaining)?;
        if self.0.control(kind, request, value, index, data, timeout)? != data.len() {
            return Err(Error::new(
                ErrorCode::Io,
                "Short OHOS USB serial control transfer",
            ));
        }
        Ok(())
    }
}

impl UsbPort {
    fn open(
        device: &usb::Device,
        cfg: &SerialEndpoint,
        deadline: std::time::Instant,
    ) -> Result<Self> {
        let (interface, input, output) = serial_interface(device).ok_or_else(|| {
            Error::new(ErrorCode::Unsupported, "No supported USB serial interface")
        })?;
        let session = Session::open(
            &device.id,
            (interface.configuration != 1).then_some(interface.configuration),
            deadline,
        )?;
        let mut driver: Box<dyn UsbSerialChip> = match (device.vid, device.pid) {
            _ if interface.class == 0x0a => {
                let control = device
                    .interfaces
                    .iter()
                    .filter(|i| {
                        i.class == 2
                            && i.subclass == 2
                            && i.configuration == interface.configuration
                            && i.alternate == 0
                            && i.number < interface.number
                    })
                    .max_by_key(|i| i.number)
                    .ok_or_else(|| {
                        Error::new(ErrorCode::Unsupported, "Missing CDC ACM control interface")
                    })?;
                session.claim(control, deadline)?;
                Box::new(CdcAcm(control.number))
            }
            (0x0403, pid) => Box::new(Ftdi::new(
                interface.number,
                pid,
                device.release_number,
                input.max_packet_size,
            )?),
            (0x10c4, _) => Box::new(Cp210x(interface.number)),
            _ => Box::new(Ch340),
        };
        session.claim(interface, deadline)?;
        let control = Control(&session, Some(deadline));
        driver.init_and_configure(&control, cfg)?;
        driver.set_dtr_rts(&control, true, true)?;
        Ok(Self {
            session,
            input: input.address,
            output: output.address,
            packet_size: input.max_packet_size,
            chip: Mutex::new(Chip {
                driver,
                lines: (true, true),
            }),
        })
    }
}

impl Duplex for UsbPort {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        let limit = bytes.len() / self.packet_size * self.packet_size;
        if limit == 0 {
            return Err(Error::new(
                ErrorCode::PacketTooBig,
                "USB serial endpoint packet exceeds read buffer",
            ));
        }
        let mut decoded = Vec::new();
        loop {
            let data = match self.session.read(self.input, false, limit) {
                Err(e) if e.code() == ErrorCode::Timeout => continue,
                result => result?,
            };
            self.chip
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .driver
                .decode_inbound(&data, &mut decoded);
            if !decoded.is_empty() {
                bytes[..decoded.len()].copy_from_slice(&decoded);
                return Ok(decoded.len());
            }
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<usize> {
        self.session
            .write(self.output, false, bytes)
            .map_err(Into::into)
    }

    fn cancel(&self) -> Result<()> {
        self.session.close().map_err(Into::into)
    }

    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        let mut chip = self.chip.lock().unwrap_or_else(|e| e.into_inner());
        let (dtr, rts) = match line {
            OutputLine::Dtr => (enabled, chip.lines.1),
            OutputLine::Rts => (chip.lines.0, enabled),
        };
        chip.driver
            .set_dtr_rts(&Control(&self.session, None), dtr, rts)?;
        chip.lines = (dtr, rts);
        Ok(())
    }

    fn line(&self, _: InputLine) -> Result<bool> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "USB serial input lines unavailable",
        ))
    }

    fn send_break(&self) -> Result<()> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "USB serial break unavailable",
        ))
    }

    fn flush(&self) -> Result<()> {
        if self.session.is_live() {
            Ok(())
        } else {
            Err(Error::disconnected())
        }
    }
}

fn select_usb(cfg: &SerialEndpoint, id: &str, timeout: std::time::Duration) -> Result<usb::Device> {
    let mut matches = usb::devices_with_timeout(timeout)?.into_iter().filter(|d| {
        (id.is_empty() || d.id == id)
            && cfg.vid.is_none_or(|vid| vid == d.vid)
            && cfg.pid.is_none_or(|pid| pid == d.pid)
            && serial_interface(d).is_some()
    });
    let device = matches
        .next()
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "OHOS USB serial device unavailable"))?;
    if matches.next().is_some() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Serial selector matches multiple devices",
        ));
    }
    Ok(device)
}

pub fn access(
    endpoint: &mut SerialEndpoint,
    op: allblue_core::AccessOperation,
    interactive: bool,
    control: &allblue_core::OpenControl,
) -> Result<allblue_core::AccessStatus> {
    use allblue_core::AccessStatus::*;
    if endpoint.android_fd.is_some() {
        return Ok(Unsupported);
    }
    let timeout = || -> Result<_> { Ok(control.remaining()?.unwrap_or(COMMAND_TIMEOUT)) };
    if let Some(id) = endpoint.path.strip_prefix(NATIVE_PREFIX) {
        return ohos::access(4, op, id, interactive, timeout()?);
    }
    let id = endpoint
        .path
        .strip_prefix(USB_PREFIX)
        .unwrap_or(&endpoint.path);
    if id.is_empty() && endpoint.vid.is_none() && endpoint.pid.is_none() {
        return Ok(SelectionNeeded);
    }
    let device = match select_usb(endpoint, id, timeout()?) {
        Ok(device) => device,
        Err(e) if e.code() == ErrorCode::InvalidArg => return Ok(SelectionNeeded),
        Err(e)
            if matches!(e.code(), ErrorCode::Unsupported | ErrorCode::NotFound)
                && !id.is_empty()
                && !endpoint.path.starts_with(USB_PREFIX) =>
        {
            return ohos::access(4, op, id, interactive, timeout()?);
        }
        Err(e) => return Err(e),
    };
    usb::right(&device.id, interactive, timeout()?)?;
    control.remaining()?;
    endpoint.path = format!("{USB_PREFIX}{}", device.id);
    Ok(Ready)
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
