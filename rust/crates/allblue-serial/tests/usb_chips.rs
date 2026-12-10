#![cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
#![forbid(unsafe_code)]

use allblue_core::{ErrorCode, Result};
use allblue_serial::{
    backend::{
        android_usb_serial::{UsbControl, UsbSerialChip},
        usb_chips::{CdcAcm, Ch340, Cp210x, Ftdi},
    },
    DataBits, Parity, SerialEndpoint, SerialFlowControl, StopBits,
};
use std::cell::RefCell;

#[derive(Debug, PartialEq)]
struct Setup(u8, u8, u16, u16, Vec<u8>);
#[derive(Default)]
struct Capture(RefCell<Vec<Setup>>, Option<u8>);
impl UsbControl for Capture {
    fn transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<()> {
        self.0
            .borrow_mut()
            .push(Setup(kind, request, value, index, data.to_vec()));
        if kind == 0xc0 {
            data.copy_from_slice(&[self.1.unwrap_or(0x30), 0]);
        }
        Ok(())
    }
}
fn options() -> SerialEndpoint {
    SerialEndpoint {
        baud_rate: 115200,
        data_bits: DataBits::Seven,
        parity: Parity::Even,
        stop_bits: StopBits::Two,
        ..SerialEndpoint::default()
    }
}

#[test]
fn ftdi_strips_each_packet_header_and_ignores_status_only_tails() -> Result<()> {
    for size in [64, 512] {
        let mut chip = Ftdi::new(0, 0x6001, 0x600, size)?;
        let payload: Vec<u8> = (0..1500).map(|i| (i % 251) as u8).collect();
        let mut urb = Vec::new();
        for chunk in payload.chunks(size - 2) {
            urb.extend([1, 0x60]);
            urb.extend(chunk);
        }
        let mut out = Vec::new();
        chip.decode_inbound(&urb, &mut out);
        chip.decode_inbound(&[1, 0x60], &mut out);
        chip.decode_inbound(&[1], &mut out);
        chip.decode_inbound(&[], &mut out);
        assert_eq!(out, payload);
        let mut status_tail = vec![0x88; size];
        status_tail[..2].copy_from_slice(&[1, 0x60]);
        status_tail.extend([1, 0x60]);
        out.clear();
        chip.decode_inbound(&status_tail, &mut out);
        assert_eq!(out, vec![0x88; size - 2]);
    }
    Ok(())
}

#[test]
fn ftdi_wire_requests_encode_fractional_baud_framing_flow_and_modem() -> Result<()> {
    let c = Capture::default();
    let mut chip = Ftdi::new(0, 0x6001, 0x600, 64)?;
    let mut cfg = options();
    cfg.flow_control = SerialFlowControl::XonXoff;
    chip.init_and_configure(&c, &cfg)?;
    chip.set_dtr_rts(&c, true, false)?;
    assert_eq!(
        *c.0.borrow(),
        [
            Setup(0x40, 0, 0, 1, vec![]),
            Setup(0x40, 4, 0x1207, 1, vec![]),
            Setup(0x40, 2, 0x1311, 0x401, vec![]),
            Setup(0x40, 3, 26, 0, vec![]),
            Setup(0x40, 1, 0x301, 1, vec![])
        ]
    );
    for (baud, value, index) in [
        (9600, 0x4138, 0),
        (921600, 0x8003, 0),
        (2_000_000, 1, 0),
        (3_000_000, 0, 0),
        (123456, 0x8018, 0),
    ] {
        cfg.baud_rate = baud;
        chip.init_and_configure(&c, &cfg)?;
        assert_eq!(
            c.0.borrow().last(),
            Some(&Setup(0x40, 3, value, index, vec![]))
        );
    }
    cfg.baud_rate = 12_000_000;
    let mut fast = Ftdi::new(1, 0x6010, 0x700, 512)?;
    fast.init_and_configure(&c, &cfg)?;
    assert_eq!(c.0.borrow().last(), Some(&Setup(0x40, 3, 0, 0x202, vec![])));
    assert_eq!(
        chip.init_and_configure(&c, &cfg).err().map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    Ok(())
}

#[test]
fn cp210x_sends_little_endian_baud_line_and_flow_blocks() -> Result<()> {
    for (mode, handshake, replace, limit) in [
        (SerialFlowControl::None, 1, 0x40, 0),
        (SerialFlowControl::RtsCts, 9, 0x80, 0),
        (SerialFlowControl::XonXoff, 1, 0x43, 16),
    ] {
        let mut chip = Cp210x(3);
        let mut cfg = options();
        cfg.flow_control = mode;
        let c = Capture::default();
        chip.init_and_configure(&c, &cfg)?;
        chip.set_dtr_rts(&c, false, true)?;
        assert_eq!(
            *c.0.borrow(),
            [
                Setup(0x41, 0, 1, 3, vec![]),
                Setup(0x41, 0x1e, 0, 3, vec![0, 0xc2, 1, 0]),
                Setup(0x41, 3, 0x722, 3, vec![]),
                Setup(
                    0x41,
                    0x13,
                    0,
                    3,
                    vec![handshake, 0, 0, 0, replace, 0, 0, 0, limit, 0, 0, 0, limit, 0, 0, 0]
                ),
                Setup(0x41, 7, 0x302, 3, vec![])
            ]
        );
    }
    Ok(())
}

#[test]
fn ch340_programs_baud_registers_line_format_and_inverted_modem_bits() -> Result<()> {
    for (rate, baud) in [
        (9600, 0xb282),
        (115200, 0xcc83),
        (230400, 0xe683),
        (300, 0xd980),
    ] {
        let mut cfg = options();
        cfg.baud_rate = rate;
        let c = Capture::default();
        Ch340.init_and_configure(&c, &cfg)?;
        Ch340.set_dtr_rts(&c, true, false)?;
        assert_eq!(
            *c.0.borrow(),
            [
                Setup(0xc0, 0x5f, 0, 0, vec![0; 2]),
                Setup(0x40, 0xa1, 0, 0, vec![]),
                Setup(0x40, 0x9a, 0x1312, baud, vec![]),
                Setup(0x40, 0x9a, 0x0f2c, 0, vec![]),
                Setup(0x40, 0x9a, 0x2518, 0xde, vec![]),
                Setup(0x40, 0x9a, 0x2727, 0, vec![]),
                Setup(0x40, 0xa4, 0xffdf, 0, vec![])
            ]
        );
    }
    Ok(())
}

#[test]
fn cdc_acm_targets_control_interface_and_non_ftdi_payloads_are_unmodified() -> Result<()> {
    let c = Capture::default();
    let mut chip = CdcAcm(4);
    chip.init_and_configure(&c, &options())?;
    chip.set_dtr_rts(&c, true, true)?;
    assert_eq!(
        *c.0.borrow(),
        [
            Setup(0x21, 0x20, 0, 4, vec![0, 0xc2, 1, 0, 2, 2, 7]),
            Setup(0x21, 0x22, 3, 4, vec![])
        ]
    );
    for chip in [
        &mut chip as &mut dyn UsbSerialChip,
        &mut Ch340,
        &mut Cp210x(0),
    ] {
        let mut bytes = Vec::new();
        chip.decode_inbound(&[1, 0x60, 0, 0xff], &mut bytes);
        assert_eq!(bytes, [1, 0x60, 0, 0xff]);
    }
    Ok(())
}

#[test]
fn older_ch340_preserves_both_bytes_of_the_baud_reload() -> Result<()> {
    let c = Capture(RefCell::default(), Some(0x27));
    Ch340.init_and_configure(&c, &options())?;
    // At 115200 baud the 6 MHz counter period is 52 + 21/256 ticks.
    assert_eq!(c.0.borrow()[2], Setup(0x40, 0x9a, 0x1312, 0xcb03, vec![]));
    assert_eq!(c.0.borrow()[3], Setup(0x40, 0x9a, 0x0f2c, 0xeb, vec![]));
    Ok(())
}
