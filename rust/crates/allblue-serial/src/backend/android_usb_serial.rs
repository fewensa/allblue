#![forbid(unsafe_code)]

use super::usb_chips::{CdcAcm, Ch340, Cp210x, Ftdi};
use crate::{OutputLine, SerialBackend, SerialEndpoint, SerialPortIo};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
};
use allblue_usb::{backend::android_fd::Device, UsbConnection, UsbEndpoint};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One complete control transfer. A short transfer is an error.
pub trait UsbControl {
    fn transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<()>;
}
impl UsbControl for Device {
    fn transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<()> {
        if self.control_transfer(kind, request, value, index, data, Duration::from_secs(5))?
            != data.len()
        {
            return Err(Error::new(ErrorCode::Io, "Short serial control transfer"));
        }
        Ok(())
    }
}
pub trait UsbSerialChip: Send + Sync {
    fn init_and_configure(&mut self, ctrl: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()>;
    fn set_dtr_rts(&mut self, ctrl: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()>;
    fn decode_inbound(&mut self, packet: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(packet);
    }
}

pub struct AndroidUsbSerialBackend;
impl SerialBackend for AndroidUsbSerialBackend {
    fn list_ports(&self) -> Result<Vec<ALLBlueDevice>> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Enumerate serial devices through the USB host",
        ))
    }
    fn watch_ports(&self, _: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Monitor serial devices through the USB host",
        ))
    }
    fn open_port(
        &self,
        cfg: &SerialEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn SerialPortIo>> {
        let mut endpoint = UsbEndpoint::default_for(cfg.vid.unwrap_or(0), cfg.pid.unwrap_or(0));
        endpoint.android_fd = cfg.android_fd;
        let mut device = Device::open(&endpoint, |vid, pid, i| {
            let vendor = matches!(
                (vid, pid),
                (0x0403, 0x6001 | 0x6010 | 0x6014 | 0x6015)
                    | (0x10c4, _)
                    | (0x1a86, 0x7523 | 0x5523)
            );
            i.class == (if vendor { 0xff } else { 0x0a })
                && i.bulk_endpoints.iter().any(|ep| (0x81..=0x8f).contains(ep))
        })?;
        let interface = device.layout.endpoints.interface;
        let size = device.layout.in_packet_size;
        if size == 0 {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Serial device requires bulk input",
            ));
        }
        let mut chip: Box<dyn UsbSerialChip> = match (device.vid, device.pid) {
            (0x0403, pid @ (0x6001 | 0x6010 | 0x6014 | 0x6015)) => {
                Box::new(Ftdi::new(interface, pid, device.revision, size)?)
            }
            (0x10c4, _) => Box::new(Cp210x(interface)),
            (0x1a86, 0x7523 | 0x5523) => Box::new(Ch340),
            _ if device.layout.class == 0x0a => {
                let comm = device.layout.control_interface.ok_or_else(|| {
                    Error::new(ErrorCode::Unsupported, "Missing CDC ACM control interface")
                })?;
                device.claim(comm)?;
                Box::new(CdcAcm(comm))
            }
            _ => {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "Unsupported USB serial device",
                ))
            }
        };
        chip.init_and_configure(&device, cfg)?;
        chip.set_dtr_rts(&device, true, true)?;
        let chip = Arc::new(Mutex::new(chip));
        let decoder = chip.clone();
        let mut decoded = Vec::new();
        let (stream, device) = device.start(sink.clone(), move |data| {
            decoded.clear();
            decoder
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .decode_inbound(data, &mut decoded);
            if !decoded.is_empty() {
                sink.push_data(&decoded);
            }
        })?;
        Ok(Arc::new(Port(Mutex::new(Some(Session {
            device,
            chip,
            stream,
            lines: (true, true),
        })))))
    }
}

struct Session {
    device: Arc<Device>,
    chip: Arc<Mutex<Box<dyn UsbSerialChip>>>,
    stream: Arc<dyn UsbConnection>,
    lines: (bool, bool),
}
struct Port(Mutex<Option<Session>>);
impl Port {
    fn stream(&self) -> Result<Arc<dyn UsbConnection>> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.stream.clone())
            .ok_or_else(Error::disconnected)
    }
}
impl SerialPortIo for Port {
    fn is_write_ready(&self) -> bool {
        self.stream().is_ok()
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.stream()?.write_packet(bytes)
    }
    fn flush(&self) -> Result<()> {
        self.stream().map(drop)
    }
    fn set_line(&self, line: OutputLine, enabled: bool) -> Result<()> {
        let mut active = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let s = active.as_mut().ok_or_else(Error::disconnected)?;
        let (dtr, rts) = match line {
            OutputLine::Dtr => (enabled, s.lines.1),
            OutputLine::Rts => (s.lines.0, enabled),
        };
        s.chip
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_dtr_rts(s.device.as_ref(), dtr, rts)?;
        s.lines = (dtr, rts);
        Ok(())
    }
    fn close(&self) -> Result<()> {
        let session = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        session.map_or(Ok(()), |s| s.stream.close())
    }
}
