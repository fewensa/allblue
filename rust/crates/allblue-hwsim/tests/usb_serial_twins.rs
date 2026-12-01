use allblue_hwsim::twins::{
    CdcAcmChipTwin, Ch340ChipTwin, Cp210xChipTwin, FtdiChipTwin, ModemLines, SerialLineCoding,
    SerialParity, SerialStopBits, TwinError, UsbSetupPacket, FTDI_DEFAULT_MODEM_STATUS,
    FTDI_FS_PACKET_SIZE, FTDI_HS_PACKET_SIZE, USB_CLASS_CDC_COMM, USB_CLASS_CDC_DATA, USB_DIR_IN,
    USB_DIR_OUT, USB_DT_CONFIG, USB_RECIP_INTERFACE, USB_REQ_GET_DESCRIPTOR, USB_TYPE_CLASS,
    USB_TYPE_STANDARD, USB_TYPE_VENDOR,
};

#[test]
fn ftdi_64b_and_512b_modem_status_headers_and_control_requests() -> Result<(), TwinError> {
    for (mut ftdi, pkt_size) in [
        (FtdiChipTwin::new("SIM-FTDI-FS"), FTDI_FS_PACKET_SIZE),
        (
            FtdiChipTwin::new_high_speed("SIM-FTDI-HS"),
            FTDI_HS_PACKET_SIZE,
        ),
    ] {
        assert_eq!(ftdi.packet_size(), pkt_size);
        // Idle poll still yields authentic 2-byte [0x01, 0x60] modem-status header
        assert_eq!(ftdi.bulk_in_packet()?, FTDI_DEFAULT_MODEM_STATUS.to_vec());

        // Configure baud 115200 (divisor 26 => 3_000_000 / 26 = 115_385), 8N1, DTR+RTS
        let set_baud = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0x03, 26, 0, 0);
        ftdi.control_transfer(set_baud, &[])?;
        assert!((ftdi.line_coding().baud_rate as i64 - 115_385).abs() <= 1);

        let set_data = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0x04, 8 | (2 << 8), 0, 0);
        ftdi.control_transfer(set_data, &[])?;
        assert_eq!(ftdi.line_coding().data_bits, 8);
        assert_eq!(ftdi.line_coding().parity, SerialParity::Even);
        assert_eq!(ftdi.line_coding().stop_bits, SerialStopBits::One);

        let set_mhs = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0x01, 0x0303, 0, 0);
        ftdi.control_transfer(set_mhs, &[])?;
        assert_eq!(
            ftdi.modem_lines(),
            ModemLines {
                dtr: true,
                rts: true
            }
        );

        let set_lat = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0x09, 2, 0, 0);
        ftdi.control_transfer(set_lat, &[])?;
        assert_eq!(ftdi.latency_timer_ms(), 2);

        // Stream full 0x00..=0xFF binary pattern across multiple USB packets
        let payload: Vec<u8> = (0..4_096).map(|i| (i & 0xFF) as u8).collect();
        ftdi.bulk_out(&payload)?;
        let packets = ftdi.drain_bulk_in_packets()?;
        let expected_packets = payload.len().div_ceil(pkt_size - 2);
        assert_eq!(packets.len(), expected_packets);

        let mut stripped = Vec::with_capacity(payload.len());
        for (idx, packet) in packets.iter().enumerate() {
            assert!(packet.len() >= 2 && packet.len() <= pkt_size);
            if idx + 1 < packets.len() {
                assert_eq!(packet.len(), pkt_size);
            }
            assert_eq!(&packet[..2], &FTDI_DEFAULT_MODEM_STATUS);
            stripped.extend_from_slice(&packet[2..]);
        }
        assert_eq!(stripped, payload);

        ftdi.inject_unplug();
        assert_eq!(ftdi.bulk_in_packet(), Err(TwinError::Disconnected));
    }
    Ok(())
}

#[test]
fn cp210x_control_protocol_and_binary_transparency() -> Result<(), TwinError> {
    let mut cp = Cp210xChipTwin::new("SIM-CP210X-01");
    assert!(!cp.uart_enabled());

    let enable = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_VENDOR | USB_RECIP_INTERFACE,
        0x00,
        1,
        0,
        0,
    );
    cp.control_transfer(enable, &[])?;
    assert!(cp.uart_enabled());

    let set_baud = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_VENDOR | USB_RECIP_INTERFACE,
        0x1E,
        0,
        0,
        4,
    );
    cp.control_transfer(set_baud, &921_600u32.to_le_bytes())?;
    let get_baud = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_VENDOR | USB_RECIP_INTERFACE,
        0x1D,
        0,
        0,
        4,
    );
    assert_eq!(
        cp.control_transfer(get_baud, &[])?,
        921_600u32.to_le_bytes()
    );

    let set_line = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_VENDOR | USB_RECIP_INTERFACE,
        0x03,
        0x0812, // 8 data bits, Odd parity, 2 stop bits
        0,
        0,
    );
    cp.control_transfer(set_line, &[])?;
    assert_eq!(
        cp.line_coding(),
        SerialLineCoding {
            baud_rate: 921_600,
            data_bits: 8,
            parity: SerialParity::Odd,
            stop_bits: SerialStopBits::Two,
        }
    );

    let set_mhs = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_VENDOR | USB_RECIP_INTERFACE,
        0x07,
        0x0301, // DTR=1, RTS=0
        0,
        0,
    );
    cp.control_transfer(set_mhs, &[])?;
    assert_eq!(
        cp.modem_lines(),
        ModemLines {
            dtr: true,
            rts: false
        }
    );

    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    cp.bulk_out(&all_bytes)?;
    assert_eq!(cp.bulk_in(512)?, all_bytes);

    cp.inject_unplug();
    assert_eq!(cp.bulk_out(b"x"), Err(TwinError::Disconnected));
    Ok(())
}

#[test]
fn ch340_vendor_registers_active_low_modem_and_stream() -> Result<(), TwinError> {
    let mut ch = Ch340ChipTwin::new("SIM-CH340-01");
    let ver = UsbSetupPacket::new(USB_DIR_IN | USB_TYPE_VENDOR, 0x5F, 0, 0, 2);
    assert_eq!(ch.control_transfer(ver, &[])?, vec![0x31, 0x00]);

    let init = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0xA1, 0, 0xCC03, 0);
    ch.control_transfer(init, &[])?;
    assert!(ch.is_initialized());
    assert!(ch.line_coding().baud_rate > 0);

    // Write LCR register 0x2518: 8 data bits (0x03) + 2 stop bits (0x04) + Even parity (0x18)
    let write_lcr = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0x9A, 0x2518, 0x001F, 0);
    ch.control_transfer(write_lcr, &[])?;
    let read_lcr = UsbSetupPacket::new(USB_DIR_IN | USB_TYPE_VENDOR, 0x95, 0x2518, 0, 2);
    assert_eq!(ch.control_transfer(read_lcr, &[])?, vec![0x1F, 0x00]);
    assert_eq!(ch.line_coding().data_bits, 8);
    assert_eq!(ch.line_coding().stop_bits, SerialStopBits::Two);
    assert_eq!(ch.line_coding().parity, SerialParity::Even);

    // Active-low modem control: bit 5 = !DTR, bit 6 = !RTS
    let dtr_on_rts_off = UsbSetupPacket::new(USB_DIR_OUT | USB_TYPE_VENDOR, 0xA4, 0x40, 0, 0);
    ch.control_transfer(dtr_on_rts_off, &[])?;
    assert_eq!(
        ch.modem_lines(),
        ModemLines {
            dtr: true,
            rts: false
        }
    );

    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    ch.bulk_out(&all_bytes)?;
    assert_eq!(ch.bulk_in(512)?, all_bytes);

    ch.inject_unplug();
    assert_eq!(ch.bulk_in(16), Err(TwinError::Disconnected));
    Ok(())
}

#[test]
fn cdc_acm_descriptors_line_coding_and_stream() -> Result<(), TwinError> {
    let mut cdc = CdcAcmChipTwin::new("SIM-CDC-01");
    let get_cfg = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD,
        USB_REQ_GET_DESCRIPTOR,
        u16::from(USB_DT_CONFIG) << 8,
        0,
        255,
    );
    let cfg = cdc.control_transfer(get_cfg, &[])?;
    assert_eq!(cfg[4], 2);
    assert_eq!(cfg[9 + 5], USB_CLASS_CDC_COMM);
    assert_eq!(cfg[9 + 9 + 7 + 5], USB_CLASS_CDC_DATA);

    let mut coding = Vec::with_capacity(7);
    coding.extend_from_slice(&460_800u32.to_le_bytes());
    coding.extend_from_slice(&[2, 2, 8]); // 2 stop bits, Even parity, 8 data bits
    let set_coding = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        0x20,
        0,
        0,
        7,
    );
    cdc.control_transfer(set_coding, &coding)?;

    let get_coding = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        0x21,
        0,
        0,
        7,
    );
    assert_eq!(cdc.control_transfer(get_coding, &[])?, coding);

    let set_lines = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        0x22,
        0x03,
        0,
        0,
    );
    cdc.control_transfer(set_lines, &[])?;
    assert_eq!(
        cdc.modem_lines(),
        ModemLines {
            dtr: true,
            rts: true
        }
    );

    let send_break = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        0x23,
        250,
        0,
        0,
    );
    cdc.control_transfer(send_break, &[])?;
    assert_eq!(cdc.last_break_ms(), Some(250));

    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    cdc.bulk_out(&all_bytes)?;
    assert_eq!(cdc.bulk_in(512)?, all_bytes);

    cdc.inject_unplug();
    assert_eq!(cdc.bulk_out(b"x"), Err(TwinError::Disconnected));
    Ok(())
}
