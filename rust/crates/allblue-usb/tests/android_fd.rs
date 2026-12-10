#![cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
#![forbid(unsafe_code)]

use allblue_core::ErrorCode;
use allblue_usb::{backend::android_fd::parse_configuration, open_usb, UsbEndpoint};
use std::os::fd::AsRawFd;

fn configuration(interfaces: &[&[u8]]) -> Vec<u8> {
    let mut bytes = vec![9, 2, 0, 0, interfaces.len() as u8, 1, 0, 0x80, 50];
    for interface in interfaces {
        bytes.extend_from_slice(interface);
    }
    let len = bytes.len() as u16;
    bytes[2..4].copy_from_slice(&len.to_le_bytes());
    bytes
}
fn interface(n: u8, alt: u8, class: u8, input: u8, output: u8, size: u16) -> Vec<u8> {
    let [lo, hi] = size.to_le_bytes();
    vec![
        9, 4, n, alt, 2, class, 0, 0, 0, 7, 5, input, 2, lo, hi, 0, 7, 5, output, 2, lo, hi, 0,
    ]
}

#[test]
fn selects_each_interface_with_its_own_endpoints_and_packet_size() -> allblue_core::Result<()> {
    let vendor = interface(1, 0, 0xff, 0x84, 3, 512);
    let printer = interface(3, 1, 7, 0x82, 1, 64);
    let data = interface(2, 0, 0x0a, 0x83, 2, 64);
    let bytes = configuration(&[&data, &vendor, &printer]);
    let mut ep = UsbEndpoint::default_for(0, 0);
    let layout = parse_configuration(&bytes, &ep, |_| true)?;
    assert_eq!(
        (
            layout.endpoints.interface,
            layout.endpoints.alternate,
            layout.endpoints.input,
            layout.endpoints.output,
            layout.in_packet_size
        ),
        (3, 1, Some(0x82), 1, 64)
    );
    let bytes = configuration(&[&data, &vendor]);
    assert_eq!(
        parse_configuration(&bytes, &ep, |_| true)?.in_packet_size,
        512
    );
    ep.interface_number = Some(2);
    assert_eq!(
        parse_configuration(&bytes, &ep, |_| true)?.endpoints.output,
        2
    );
    ep.in_endpoint = Some(0x84);
    assert_eq!(
        parse_configuration(&bytes, &ep, |_| true)
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::NotFound)
    );
    Ok(())
}

#[test]
fn ignores_interrupt_endpoints_and_resolves_cdc_union() -> allblue_core::Result<()> {
    let control = [
        9, 4, 4, 0, 1, 2, 2, 1, 0, 5, 0x24, 6, 4, 7, 7, 5, 0x81, 3, 16, 0, 1,
    ];
    let other = [9, 4, 1, 0, 0, 2, 2, 1, 0];
    let mut data = interface(7, 0, 0x0a, 0x82, 2, 512);
    data[4] = 3;
    data.extend_from_slice(&[7, 5, 0x84, 3, 16, 0, 1]);
    let mut ep = UsbEndpoint::default_for(0, 0);
    let bytes = configuration(&[&other, &control, &data]);
    let layout = parse_configuration(&bytes, &ep, |_| true)?;
    assert_eq!(
        (layout.endpoints.interface, layout.control_interface),
        (7, Some(4))
    );
    ep.in_endpoint = Some(0x84);
    assert!(parse_configuration(&bytes, &ep, |_| true).is_err());
    Ok(())
}

#[test]
fn rejects_truncation_zero_lengths_and_orphan_endpoints() {
    let ep = UsbEndpoint::default_for(0, 0);
    for broken in [
        &[0, 4][..],
        &[1, 4],
        &[9, 4, 1],
        &[2, 5],
        &[7, 5, 0x81, 2, 64, 0, 0],
    ] {
        assert_eq!(
            parse_configuration(&configuration(&[broken]), &ep, |_| true)
                .err()
                .map(|e| e.code()),
            Some(ErrorCode::Io)
        );
    }
    let bytes = configuration(&[&interface(1, 0, 7, 0x81, 1, 64)]);
    for n in 0..bytes.len() {
        assert!(parse_configuration(&bytes[..n], &ep, |_| true).is_err());
    }
}
#[test]
fn fd_routing_rejects_non_usb_input_and_preserves_caller_ownership() -> std::io::Result<()> {
    let file = std::fs::File::open("/dev/null")?;
    let mut ep = UsbEndpoint::default_for(0, 0);
    ep.android_fd = Some(file.as_raw_fd());
    assert_eq!(
        open_usb(ep).err().map(|e| e.code()),
        Some(ErrorCode::InvalidArg)
    );
    assert!(file.metadata().is_ok());
    Ok(())
}
