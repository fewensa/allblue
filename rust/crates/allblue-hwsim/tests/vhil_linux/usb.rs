use super::{available, TestResult, LIMIT};
use allblue_core::{Channel, WriteMode};
use allblue_hwsim::{
    bus::linux_usbip_server::{UsbIpServer, UsbPeripheral, CONTROLLER},
    twins::*,
};
use allblue_serial::{backend::AndroidUsbSerialBackend, SerialChannelDriver, SerialEndpoint};
use allblue_usb::{open_usb, UsbBackend, UsbEndpoint};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    net::TcpStream,
    os::fd::AsRawFd,
    path::Path,
    time::Instant,
};

fn gate() -> Result<bool, Box<dyn std::error::Error>> {
    available(
        "USB/IP",
        OpenOptions::new()
            .write(true)
            .open(Path::new(CONTROLLER).join("attach"))
            .map(drop),
    )
}
fn echo(ch: &Channel, size: usize) -> TestResult {
    let watch = ch.watch();
    let mut echoed = vec![0; 4096];
    let mut watched = vec![0; 4096];
    for start in (0..size).step_by(4096) {
        let data: Vec<_> = (start..start + 4096)
            .map(|i| (i.wrapping_mul(17) ^ (i >> 8)) as u8)
            .collect();
        ch.write(&data, WriteMode::Default)?;
        ch.read_exact(&mut echoed, LIMIT)?;
        assert_eq!(echoed, data);
        let deadline = Instant::now() + LIMIT;
        let mut n = 0;
        while n < watched.len() {
            n += watch.try_read(&mut watched[n..])?;
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(watched, data);
    }
    Ok(())
}
#[test]
fn usbip_printers_vendor_and_android_fd() -> TestResult {
    if !gate()? {
        return Ok(());
    }
    let printer = |name| {
        let mut p = UsbPrinter0x07Twin::new(name);
        p.set_echo_enabled(true);
        UsbPeripheral::Printer(p)
    };
    let mut vendor = UsbVendor0xFFTwin::new("SIM-VND");
    vendor.set_echo_pair(2, 0x82);
    let server = UsbIpServer::start(vec![
        printer("SIM-PRN-01"),
        printer("SIM-PRN-02"),
        UsbPeripheral::Vendor(vendor),
    ])?;
    let mut ports = (0..3)
        .map(|i| server.attach(i))
        .collect::<std::io::Result<Vec<_>>>()?;
    for (i, serial) in ["SIM-PRN-01", "SIM-PRN-02"].into_iter().enumerate() {
        let node = ports[i].wait_usbfs(LIMIT)?;
        let fd = OpenOptions::new().read(true).write(true).open(node)?;
        let mut ep = UsbEndpoint::default_for(DEFAULT_PRINTER_VID, DEFAULT_PRINTER_PID);
        ep.android_fd = Some(fd.as_raw_fd());
        let dev =
            allblue_usb::backend::android_fd::Device::open(&ep, |_, _, iface| iface.class == 7)?;
        let mut id = [0; 255];
        let n = dev.control_transfer(0xa1, 0, 0, 0, &mut id, LIMIT)?;
        let expected = format!("MFG:ALLBlue;MDL:VirtualThermal;CMD:ESC;SN:{serial};");
        assert_eq!(u16::from_be_bytes([id[0], id[1]]) as usize, n);
        assert_eq!(&id[2..n], expected.as_bytes());
        drop(dev);
        ep.android_fd = None;
        ep.serial_number = Some(serial.into());
        let ch = open_usb(ep)?;
        echo(&ch, 1024 * 1024)?;
        ch.close()?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(ports[2].wait_usbfs(LIMIT)?)?;
    for (backend, fd) in [
        (UsbBackend::WinUsb, None),
        (UsbBackend::Libusb, None),
        (UsbBackend::Auto, Some(file.try_clone()?)),
    ] {
        let mut ep = UsbEndpoint::default_for(DEFAULT_VENDOR_VID, DEFAULT_VENDOR_PID);
        ep.serial_number = Some("SIM-VND".into());
        ep.backend = backend;
        ep.interface_number = Some(1);
        ep.android_fd = fd.as_ref().map(AsRawFd::as_raw_fd);
        let ch = open_usb(ep)?;
        echo(&ch, 4096)?;
        if fd.is_some() {
            super::unplug(&ch, || ports[2].disconnect())?;
        }
        ch.close()?;
    }
    Ok(())
}

#[test]
fn usbip_serial_chips_via_usbfs() -> TestResult {
    if !gate()? {
        return Ok(());
    }
    for twin in [
        UsbPeripheral::Ftdi(FtdiChipTwin::new("SIM-FTDI")),
        UsbPeripheral::Cp210x(Cp210xChipTwin::new("SIM-CP")),
        UsbPeripheral::Ch340(Ch340ChipTwin::new("SIM-CH")),
        UsbPeripheral::CdcAcm(CdcAcmChipTwin::new("SIM-CDC")),
    ] {
        let (vid, pid) = (twin.identity().vid, twin.identity().pid);
        let server = UsbIpServer::start(vec![twin])?;
        let port = server.attach(0)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(port.wait_usbfs(LIMIT)?)?;
        let mut ep = SerialEndpoint::new("usbfs");
        ep.android_fd = Some(file.as_raw_fd());
        ep.vid = Some(vid);
        ep.pid = Some(pid);
        let ch = SerialChannelDriver::open(&AndroidUsbSerialBackend, ep)?;
        echo(&ch, if vid == FTDI_VID { 256 * 1024 } else { 4096 })?;
        ch.close()?;
    }
    Ok(())
}

fn urb(cmd: u32, seq: u32, dir: u32, ep: u32, field: u32, len: u32) -> Vec<u8> {
    let mut h = Vec::new();
    for word in [cmd, seq, 0x10001, dir, ep, field, len, 0, 0, 0, 0, 0] {
        h.extend(word.to_be_bytes());
    }
    h
}
#[test]
fn usbip_loopback_listing_import_submit_and_unlink() -> TestResult {
    let mut printer = UsbPrinter0x07Twin::new("SIM-PRN");
    printer.set_echo_enabled(true);
    let server = UsbIpServer::start(vec![UsbPeripheral::Printer(printer)])?;
    let mut socket = TcpStream::connect(server.address())?;
    socket.set_read_timeout(Some(LIMIT))?;
    socket.write_all(&[1, 17, 128, 5, 0, 0, 0, 0])?;
    let mut list = Vec::new();
    socket.read_to_end(&mut list)?;
    assert_eq!(&list[..12], &[1, 17, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(list.len(), 12 + 312 + 4);
    assert_eq!(&list[12 + 312..], &[7, 1, 2, 0]);
    let mut socket = TcpStream::connect(server.address())?;
    socket.set_read_timeout(Some(LIMIT))?;
    socket.write_all(&[1, 17, 128, 3, 0, 0, 0, 0])?;
    socket.write_all(&list[268..300])?;
    let mut record = [0; 320];
    socket.read_exact(&mut record)?;
    assert_eq!(&record[..8], &[1, 17, 0, 3, 0, 0, 0, 0]);
    assert_eq!(&record[8..], &list[12..324]);
    let mut descriptor = urb(1, 1, 1, 0, 0, 18);
    descriptor[40..48].copy_from_slice(&[0x80, 6, 0, 1, 0, 0, 18, 0]);
    socket.write_all(&descriptor)?;
    let mut reply = [0; 48];
    socket.read_exact(&mut reply)?;
    assert_eq!(reply[27], 18);
    let mut desc = [0; 18];
    socket.read_exact(&mut desc)?;
    assert_eq!(&desc[..2], &[18, 1]);
    socket.write_all(&urb(1, 2, 1, 2, 0, 8))?;
    socket.write_all(&urb(2, 3, 0, 0, 2, 0))?;
    socket.read_exact(&mut reply)?;
    assert_eq!(&reply[..8], &[0, 0, 0, 4, 0, 0, 0, 3]);
    assert_eq!(&reply[20..24], &(-104i32).to_be_bytes());
    socket.write_all(&urb(1, 4, 1, 2, 0, 8))?;
    socket.write_all(&urb(1, 5, 0, 1, 0, 4))?;
    socket.write_all(b"echo")?;
    for seq in [5, 4] {
        socket.read_exact(&mut reply)?;
        assert_eq!(reply[3], 3);
        assert_eq!(reply[7], seq);
        assert_eq!(reply[27], 4);
    }
    let mut data = [0; 4];
    socket.read_exact(&mut data)?;
    assert_eq!(&data, b"echo");
    Ok(())
}
