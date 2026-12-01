use allblue_hwsim::twins::{
    FragmentationPattern, TwinError, UsbPrinter0x07Twin, UsbSetupPacket, UsbVendor0xFFTwin,
    DEFAULT_PRINTER_EP_IN, DEFAULT_PRINTER_EP_OUT, DEFAULT_PRINTER_PID,
    DEFAULT_PRINTER_PORT_STATUS, DEFAULT_PRINTER_VID, PRINTER_REQ_GET_DEVICE_ID,
    PRINTER_REQ_GET_PORT_STATUS, PRINTER_REQ_SOFT_RESET, USB_CLASS_PRINTER, USB_CLASS_VENDOR,
    USB_DIR_IN, USB_DIR_OUT, USB_DT_CONFIG, USB_DT_DEVICE, USB_DT_STRING, USB_RECIP_INTERFACE,
    USB_REQ_GET_DESCRIPTOR, USB_REQ_GET_INTERFACE, USB_REQ_SET_INTERFACE, USB_TYPE_CLASS,
    USB_TYPE_STANDARD, USB_TYPE_VENDOR,
};

fn decode_utf16le_string_desc(desc: &[u8]) -> Option<String> {
    if desc.len() < 2 || desc[1] != USB_DT_STRING || usize::from(desc[0]) != desc.len() {
        return None;
    }
    let units: Vec<u16> = desc[2..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

#[test]
fn usb_printer_ieee1284_serial_discrimination_and_bulk_nak() -> Result<(), TwinError> {
    let mut prn1 = UsbPrinter0x07Twin::new("SIM-PRN-01");
    let mut prn2 = UsbPrinter0x07Twin::new("SIM-PRN-02");

    // Both share identical VID:PID and Printer Class 0x07 descriptors
    let get_dev = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD,
        USB_REQ_GET_DESCRIPTOR,
        u16::from(USB_DT_DEVICE) << 8,
        0,
        18,
    );
    let dev1 = prn1.control_transfer(get_dev, &[])?;
    let dev2 = prn2.control_transfer(get_dev, &[])?;
    assert_eq!(dev1, dev2);
    assert_eq!(u16::from_le_bytes([dev1[8], dev1[9]]), DEFAULT_PRINTER_VID);
    assert_eq!(
        u16::from_le_bytes([dev1[10], dev1[11]]),
        DEFAULT_PRINTER_PID
    );

    let get_cfg = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD,
        USB_REQ_GET_DESCRIPTOR,
        u16::from(USB_DT_CONFIG) << 8,
        0,
        255,
    );
    let cfg = prn1.control_transfer(get_cfg, &[])?;
    assert_eq!(cfg[1], USB_DT_CONFIG);
    assert_eq!(cfg[9 + 5], USB_CLASS_PRINTER);

    // Discriminate identical VID:PID printers via String Descriptor #3 and IEEE-1284 GET_DEVICE_ID
    let get_sn = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD,
        USB_REQ_GET_DESCRIPTOR,
        (u16::from(USB_DT_STRING) << 8) | 3,
        0x0409,
        255,
    );
    assert_eq!(
        decode_utf16le_string_desc(&prn1.control_transfer(get_sn, &[])?),
        Some("SIM-PRN-01".to_string())
    );
    assert_eq!(
        decode_utf16le_string_desc(&prn2.control_transfer(get_sn, &[])?),
        Some("SIM-PRN-02".to_string())
    );

    let get_id = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        PRINTER_REQ_GET_DEVICE_ID,
        0,
        0,
        256,
    );
    let id1 = prn1.control_transfer(get_id, &[])?;
    let id2 = prn2.control_transfer(get_id, &[])?;
    assert_eq!(usize::from(u16::from_be_bytes([id1[0], id1[1]])), id1.len());
    assert_eq!(
        &id1[2..],
        b"MFG:ALLBlue;MDL:VirtualThermal;CMD:ESC;SN:SIM-PRN-01;"
    );
    assert_eq!(
        &id2[2..],
        b"MFG:ALLBlue;MDL:VirtualThermal;CMD:ESC;SN:SIM-PRN-02;"
    );

    let get_status = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        PRINTER_REQ_GET_PORT_STATUS,
        0,
        0,
        1,
    );
    assert_eq!(
        prn1.control_transfer(get_status, &[])?,
        vec![DEFAULT_PRINTER_PORT_STATUS]
    );

    // Bulk OUT NAK backpressure + Bulk IN status framing + SOFT_RESET
    prn1.inject_nak_out(2);
    assert_eq!(
        prn1.bulk_out(DEFAULT_PRINTER_EP_OUT, b"RASTER"),
        Err(TwinError::NakBackpressure)
    );
    assert_eq!(
        prn1.bulk_out(DEFAULT_PRINTER_EP_OUT, b"RASTER"),
        Err(TwinError::NakBackpressure)
    );
    prn1.register_status_response(b"\x10\x04\x01".to_vec(), vec![0x12, 0x00, 0xFF]);
    assert_eq!(prn1.bulk_out(DEFAULT_PRINTER_EP_OUT, b"RASTER")?, 6);
    assert_eq!(prn1.bulk_out(DEFAULT_PRINTER_EP_OUT, b"\x10\x04\x01")?, 3);
    prn1.set_fragmentation(FragmentationPattern::Fixed(2));
    assert_eq!(prn1.bulk_in(DEFAULT_PRINTER_EP_IN, 64)?, vec![0x12, 0x00]);
    assert_eq!(prn1.bulk_in(DEFAULT_PRINTER_EP_IN, 64)?, vec![0xFF]);

    let soft_reset = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_CLASS | USB_RECIP_INTERFACE,
        PRINTER_REQ_SOFT_RESET,
        0,
        0,
        0,
    );
    prn1.push_status_frame(&[0xAA, 0xBB])?;
    prn1.control_transfer(soft_reset, &[])?;
    assert!(prn1.bulk_in(DEFAULT_PRINTER_EP_IN, 64)?.is_empty());

    prn1.inject_unplug();
    assert_eq!(
        prn1.bulk_out(DEFAULT_PRINTER_EP_OUT, b"x"),
        Err(TwinError::Disconnected)
    );
    Ok(())
}

#[test]
fn usb_vendor_composite_multi_interface_and_unplug_fault() -> Result<(), TwinError> {
    let mut vendor = UsbVendor0xFFTwin::new("SIM-VND-01");
    let get_cfg = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD,
        USB_REQ_GET_DESCRIPTOR,
        u16::from(USB_DT_CONFIG) << 8,
        0,
        255,
    );
    let cfg = vendor.control_transfer(get_cfg, &[])?;
    assert_eq!(cfg[4], 2); // 2 interfaces
    assert_eq!(cfg[9 + 5], USB_CLASS_VENDOR);

    vendor.claim_interface(0)?;
    vendor.claim_interface(1)?;
    assert_eq!(
        vendor.claim_interface(2),
        Err(TwinError::InvalidInterface(2))
    );
    assert!(vendor.is_interface_claimed(1));

    let set_alt = UsbSetupPacket::new(
        USB_DIR_OUT | USB_TYPE_STANDARD | USB_RECIP_INTERFACE,
        USB_REQ_SET_INTERFACE,
        0,
        1,
        0,
    );
    vendor.control_transfer(set_alt, &[])?;
    let get_alt = UsbSetupPacket::new(
        USB_DIR_IN | USB_TYPE_STANDARD | USB_RECIP_INTERFACE,
        USB_REQ_GET_INTERFACE,
        0,
        1,
        1,
    );
    assert_eq!(vendor.control_transfer(get_alt, &[])?, vec![0]);

    let vendor_in = UsbSetupPacket::new(USB_DIR_IN | USB_TYPE_VENDOR, 0x42, 0x0099, 0, 2);
    assert_eq!(vendor.control_transfer(vendor_in, &[])?, vec![0x42, 0x99]);
    assert_eq!(vendor.vendor_requests().len(), 1);

    vendor.set_echo_pair(0x01, 0x81);
    vendor.set_echo_pair(0x02, 0x82);
    assert_eq!(vendor.bulk_out(0x01, b"aux-ctrl")?, 8);
    assert_eq!(vendor.bulk_out(0x02, b"primary-stream")?, 14);
    assert_eq!(vendor.bulk_in(0x81, 64)?, b"aux-ctrl");
    assert_eq!(vendor.bulk_in(0x82, 64)?, b"primary-stream");
    assert_eq!(
        vendor.bulk_out(0x82, b"bad"),
        Err(TwinError::InvalidEndpoint(0x82))
    );

    // Abrupt mid-transfer physical cable unplug
    vendor.set_unplug_after_out_bytes(Some(30));
    assert_eq!(
        vendor.bulk_out(0x02, b"0123456789"),
        Err(TwinError::Disconnected)
    );
    assert!(!vendor.is_connected());
    assert_eq!(vendor.bulk_in(0x82, 64), Err(TwinError::Disconnected));
    Ok(())
}
