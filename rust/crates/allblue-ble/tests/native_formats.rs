use allblue_ble::MacAddress;

#[path = "../src/backend/windows_winrt/address.rs"]
mod address;
#[path = "../src/backend/apple_cb/manufacturer.rs"]
mod manufacturer;

#[test]
fn windows_device_ids_preserve_all_six_octets() {
    for value in [0, 0x0001_0203_0405, 0xaabb_ccdd_eeff, 0xffff_ffff_ffff] {
        assert_eq!(
            address::parse_address(&address::format_address(value)),
            Some(value)
        );
    }
    assert_eq!(
        address::format_address(0x000a_bcde_00ff),
        "00:0A:BC:DE:00:FF"
    );
    assert_eq!(
        address::parse_address("aa:bb:cc:dd:ee:ff"),
        Some(0xaabb_ccdd_eeff)
    );
    for id in [
        "",
        "+a:00:11:22:33:44",
        "00:01:02:03:04",
        "00:01:02:03:04:05:06",
        "00:01:02:03:04:g5",
    ] {
        assert_eq!(address::parse_address(id), None);
    }
}

#[test]
fn manufacturer_company_id_precedes_the_unmodified_payload() {
    assert_eq!(manufacturer::split_manufacturer(&[]), None);
    assert_eq!(manufacturer::split_manufacturer(&[0x34]), None);
    assert_eq!(
        manufacturer::split_manufacturer(&[0x34, 0x12]),
        Some((0x1234, vec![]))
    );
    assert_eq!(
        manufacturer::split_manufacturer(&[0x34, 0x12, 6, 5, 4, 3, 2, 1]),
        Some((0x1234, vec![6, 5, 4, 3, 2, 1]))
    );
}
