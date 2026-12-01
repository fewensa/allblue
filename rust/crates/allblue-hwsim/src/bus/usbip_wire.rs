//! USB/IP management records and URB headers use network order; USB setup uses little endian.
use super::usbip_peripheral::UsbPeripheral;
use crate::twins::{TwinError, UsbSetupPacket};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

pub(super) const VERSION: u16 = 0x0111;
pub(super) const DEVLIST: u16 = 0x8005;
pub(super) const IMPORT: u16 = 0x8003;

pub(super) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid USB/IP request")
}
pub(super) fn common(code: u16, status: u32) -> Vec<u8> {
    let mut out = VERSION.to_be_bytes().to_vec();
    out.extend(code.to_be_bytes());
    out.extend(status.to_be_bytes());
    out
}
pub(super) fn busid(index: usize) -> [u8; 32] {
    let mut id = [0; 32];
    let name = format!("1-{}", index + 1);
    id[..name.len()].copy_from_slice(name.as_bytes());
    id
}
pub(super) fn speed(dev: &UsbPeripheral) -> u32 {
    if dev
        .interfaces()
        .iter()
        .flat_map(|i| &i.endpoints)
        .any(|ep| ep.max_packet_size > 64)
    {
        3
    } else {
        2
    }
}

pub(super) fn record(index: usize, dev: &UsbPeripheral, with_interfaces: bool) -> Vec<u8> {
    let mut data = vec![0; 256];
    let path = format!("/virtual/usb/1-{}", index + 1);
    data[..path.len()].copy_from_slice(path.as_bytes());
    data.extend(busid(index));
    for n in [1, index as u32 + 1, speed(dev)] {
        data.extend(n.to_be_bytes());
    }
    let id = dev.identity();
    for n in [id.vid, id.pid, id.bcd_device] {
        data.extend(n.to_be_bytes());
    }
    data.extend([
        id.device_class,
        id.device_subclass,
        id.device_protocol,
        1,
        1,
        dev.interfaces().len() as u8,
    ]);
    if with_interfaces {
        for i in dev.interfaces() {
            data.extend([i.class, i.subclass, i.protocol, 0]);
        }
    }
    data
}

fn word(h: &[u8; 48], offset: usize) -> u32 {
    u32::from_be_bytes([h[offset], h[offset + 1], h[offset + 2], h[offset + 3]])
}
struct Submit {
    seq: u32,
    ep: u8,
    size: usize,
    setup: UsbSetupPacket,
    data: Vec<u8>,
}
enum Command {
    Submit(Submit),
    Unlink(u32, u32),
}
fn read_command(r: &mut TcpStream, devid: u32) -> io::Result<Command> {
    let mut h = [0; 48];
    r.read_exact(&mut h)?;
    if word(&h, 8) != devid {
        return Err(invalid());
    }
    let seq = word(&h, 4);
    match word(&h, 0) {
        2 => Ok(Command::Unlink(seq, word(&h, 20))),
        1 => {
            let size = word(&h, 24) as usize;
            let dir = word(&h, 12);
            let ep = word(&h, 16);
            if size > 16 * 1024 * 1024
                || dir > 1
                || ep > 15
                || !matches!(word(&h, 32), 0 | u32::MAX)
            {
                return Err(invalid());
            }
            let mut data = vec![0; if dir == 0 { size } else { 0 }];
            r.read_exact(&mut data)?;
            let le = |i| u16::from_le_bytes([h[i], h[i + 1]]);
            let setup = UsbSetupPacket::new(h[40], h[41], le(42), le(44), le(46));
            Ok(Command::Submit(Submit {
                seq,
                ep: ep as u8 | ((dir as u8) << 7),
                size,
                setup,
                data,
            }))
        }
        _ => Err(invalid()),
    }
}

fn reply(
    w: &mut TcpStream,
    code: u32,
    seq: u32,
    status: i32,
    actual: usize,
    data: &[u8],
) -> io::Result<()> {
    let mut h = [0; 48];
    h[..4].copy_from_slice(&code.to_be_bytes());
    h[4..8].copy_from_slice(&seq.to_be_bytes());
    h[20..24].copy_from_slice(&status.to_be_bytes());
    h[24..28].copy_from_slice(&(actual as u32).to_be_bytes());
    w.write_all(&h)?;
    w.write_all(data)
}

pub(super) fn transfers(
    mut socket: TcpStream,
    devid: u32,
    twin: &Arc<Mutex<UsbPeripheral>>,
) -> io::Result<()> {
    let mut reader = socket.try_clone()?;
    let (tx, rx) = mpsc::sync_channel(8);
    thread::scope(|scope| {
        scope.spawn(move || {
            while let Ok(command) = read_command(&mut reader, devid) {
                if tx.send(command).is_err() {
                    break;
                }
            }
        });
        let result = service(&mut socket, rx, twin);
        let _ = socket.shutdown(std::net::Shutdown::Both);
        result
    })
}
fn service(
    socket: &mut TcpStream,
    rx: mpsc::Receiver<Command>,
    twin: &Mutex<UsbPeripheral>,
) -> io::Result<()> {
    let mut pending = VecDeque::new();
    loop {
        let request = if pending.is_empty() {
            rx.recv().ok()
        } else {
            match rx.recv_timeout(Duration::from_millis(2)) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        };
        match request {
            Some(Command::Unlink(seq, target)) => {
                let found = pending.iter().position(|u: &Submit| u.seq == target);
                if let Some(i) = found {
                    pending.remove(i);
                }
                reply(
                    socket,
                    4,
                    seq,
                    if found.is_some() { -104 } else { 0 },
                    0,
                    &[],
                )?;
            }
            Some(Command::Submit(s)) => {
                if pending.len() >= 128 {
                    return Err(invalid());
                }
                pending.push_back(s);
            }
            None if pending.is_empty() => return Ok(()),
            None => (),
        }
        let mut blocked = [false; 256];
        for _ in 0..pending.len() {
            let Some(s) = pending.pop_front() else { break };
            if blocked[s.ep as usize] {
                pending.push_back(s);
                continue;
            }
            let result = twin
                .lock()
                .map_err(|_| io::Error::other("USB lock poisoned"))?
                .transfer(s.ep, s.setup, &s.data, s.size);
            match result {
                Ok((count, data)) if count <= s.size => reply(socket, 3, s.seq, 0, count, &data)?,
                Err(TwinError::NakBackpressure) => {
                    blocked[s.ep as usize] = true;
                    pending.push_back(s);
                }
                Err(TwinError::Disconnected) => return Ok(()),
                _ => reply(socket, 3, s.seq, -32, 0, &[])?,
            }
        }
    }
}
