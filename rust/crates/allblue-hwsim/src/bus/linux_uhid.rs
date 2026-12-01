//! Linux UHID ABI. Each read or write transfers one packed, native-endian event.
use crate::twins::{HidNumberedTwin, HidUnnumbered0x00Twin};
use rustix::fs::OFlags;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub enum HidPeripheral {
    Unnumbered(HidUnnumbered0x00Twin),
    Numbered(HidNumberedTwin),
}

macro_rules! with_twin {
    ($device:expr, $t:ident => $expr:expr) => {
        match $device {
            HidPeripheral::Unnumbered($t) => $expr,
            HidPeripheral::Numbered($t) => $expr,
        }
    };
}

const MAX_REPORT: usize = 4096;
const CREATE: u32 = 11;
const INPUT: u32 = 12;
const OUTPUT: u32 = 6;
const GET: u32 = 9;
const SET: u32 = 13;
const DESTROY: u32 = 1;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid UHID event")
}

fn create(twin: &HidPeripheral) -> io::Result<Vec<u8>> {
    let (serial, vid, pid, desc) =
        with_twin!(twin, t => (t.serial_number(), t.vid(), t.pid(), t.report_descriptor()));
    if serial.is_empty() || serial.len() >= 64 || serial.contains('\0') {
        return Err(invalid());
    }
    let mut body = vec![0; 276];
    body[..11].copy_from_slice(b"ALLBlue HID");
    body[192..192 + serial.len()].copy_from_slice(serial.as_bytes());
    body[256..258].copy_from_slice(&(desc.len() as u16).to_ne_bytes());
    body[258..260].copy_from_slice(&3u16.to_ne_bytes());
    body[260..264].copy_from_slice(&u32::from(vid).to_ne_bytes());
    body[264..268].copy_from_slice(&u32::from(pid).to_ne_bytes());
    body.extend_from_slice(desc);
    Ok(body)
}

fn send(mut fd: &File, kind: u32, body: &[u8]) -> io::Result<()> {
    let mut packet = kind.to_ne_bytes().to_vec();
    packet.extend_from_slice(body);
    if fd.write(&packet)? != packet.len() {
        return Err(io::Error::other("short UHID write"));
    }
    Ok(())
}

fn count(bytes: &[u8], offset: usize) -> io::Result<usize> {
    let field = bytes.get(offset..offset + 2).ok_or_else(invalid)?;
    Ok(u16::from_ne_bytes([field[0], field[1]]) as usize)
}

fn dispatch(twin: &mut HidPeripheral, packet: &[u8]) -> io::Result<Option<(u32, Vec<u8>)>> {
    let (kind, body) = packet.split_at_checked(4).ok_or_else(invalid)?;
    let kind = u32::from_ne_bytes(kind.try_into().map_err(|_| invalid())?);
    match kind {
        OUTPUT => {
            let len = count(body, MAX_REPORT)?;
            if body.get(MAX_REPORT + 2) != Some(&1) || len > MAX_REPORT {
                return Err(invalid());
            }
            with_twin!(twin, t => t.handle_output_report_wire(&body[..len]))
                .map_err(io::Error::other)?;
            Ok(None)
        }
        GET | SET => {
            let header = body.get(..6).ok_or_else(invalid)?;
            let mut reply = header[..4].to_vec();
            let result = if header[5] != 0 {
                Err(invalid())
            } else if kind == GET {
                with_twin!(twin, t => t.handle_get_feature_wire(header[4]))
                    .map_err(io::Error::other)
            } else {
                let size = count(body, 6)?;
                let data = body.get(8..8 + size).ok_or_else(invalid)?;
                with_twin!(twin, t => t.handle_set_feature_wire(data))
                    .map(|()| Vec::new())
                    .map_err(io::Error::other)
            };
            let status = if result.is_ok() { 0u16 } else { 5 };
            reply.extend(status.to_ne_bytes());
            if kind == GET {
                let bytes = result.unwrap_or_default();
                reply.extend((bytes.len() as u16).to_ne_bytes());
                reply.extend(bytes);
            }
            Ok(Some((kind + 1, reply)))
        }
        _ => Ok(None),
    }
}

fn flush_input(fd: &File, twin: &mut HidPeripheral) -> io::Result<()> {
    while let Some(bytes) =
        with_twin!(twin, t => t.pop_input_report_wire()).map_err(io::Error::other)?
    {
        let mut body = (bytes.len() as u16).to_ne_bytes().to_vec();
        body.extend(bytes);
        send(fd, INPUT, &body)?;
    }
    Ok(())
}

pub struct UhidVirtualDevice {
    fd: File,
    twin: Arc<Mutex<HidPeripheral>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<io::Result<()>>>,
    serial: String,
}

impl UhidVirtualDevice {
    pub fn open(twin: HidPeripheral) -> io::Result<Self> {
        let fd = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NONBLOCK.bits() as i32)
            .open("/dev/uhid")?;
        send(&fd, CREATE, &create(&twin)?)?;
        let serial = with_twin!(&twin, t => t.serial_number().to_owned());
        let twin = Arc::new(Mutex::new(twin));
        let stop = Arc::new(AtomicBool::new(false));
        let mut reader = fd.try_clone()?;
        let state = twin.clone();
        let stopping = stop.clone();
        let worker = thread::Builder::new().name("uhid".into()).spawn(move || {
            let mut packet = [0; 4380];
            while !stopping.load(Ordering::Acquire) {
                match reader.read(&mut packet) {
                    Ok(n) => {
                        let mut twin = state
                            .lock()
                            .map_err(|_| io::Error::other("UHID lock poisoned"))?;
                        if let Some((kind, body)) = dispatch(&mut twin, &packet[..n])? {
                            send(&reader, kind, &body)?;
                        }
                        flush_input(&reader, &mut twin)?;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })?;
        Ok(Self {
            fd,
            twin,
            stop,
            worker: Some(worker),
            serial,
        })
    }

    pub fn wait_hidraw(&self, timeout: Duration) -> io::Result<PathBuf> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Ok(nodes) = std::fs::read_dir("/sys/class/hidraw") {
                for node in nodes {
                    let node = node?;
                    if std::fs::read_to_string(node.path().join("device/uevent")).is_ok_and(|s| {
                        s.lines()
                            .any(|l| l.strip_prefix("HID_UNIQ=") == Some(&self.serial))
                    }) {
                        let path = PathBuf::from("/dev").join(node.file_name());
                        if path.exists() {
                            return Ok(path);
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "virtual hidraw device did not appear",
        ))
    }

    pub fn push_input_report(&self, id: u8, data: &[u8]) -> io::Result<()> {
        let mut twin = self
            .twin
            .lock()
            .map_err(|_| io::Error::other("UHID lock poisoned"))?;
        with_twin!(&mut *twin, t => t.queue_input_report(id, data)).map_err(io::Error::other)?;
        flush_input(&self.fd, &mut twin)
    }
}

impl Drop for UhidVirtualDevice {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = send(&self.fd, DESTROY, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbered_feature_transactions() -> io::Result<()> {
        let mut twin = HidPeripheral::Numbered(HidNumberedTwin::new("SIM-HID"));
        let create = create(&twin)?;
        assert_eq!(&create[192..199], b"SIM-HID");
        let mut request = SET.to_ne_bytes().to_vec();
        request.extend(42u32.to_ne_bytes());
        request.extend([5, 0]);
        request.extend(3u16.to_ne_bytes());
        request.extend([5, 7, 8]);
        let (kind, reply) = dispatch(&mut twin, &request)?.ok_or_else(invalid)?;
        assert_eq!(kind, 14);
        assert_eq!(
            reply,
            request[4..8]
                .iter()
                .chain(&[0, 0])
                .copied()
                .collect::<Vec<_>>()
        );
        request[..4].copy_from_slice(&GET.to_ne_bytes());
        let (kind, reply) = dispatch(&mut twin, &request[..10])?.ok_or_else(invalid)?;
        assert_eq!(kind, 10);
        assert_eq!(count(&reply, 6)?, 65);
        assert_eq!(&reply[8..11], &[5, 7, 8]);
        Ok(())
    }
}
