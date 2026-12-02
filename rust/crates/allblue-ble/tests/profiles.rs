use allblue_ble::*;
use allblue_core::{ErrorCode, WriteMode};

fn uuid(s: &str) -> Uuid {
    s.parse().unwrap_or_else(|e| panic!("{s}: {e}"))
}

fn service(id: &str, chars: &[(&str, u8)]) -> DiscoveredService {
    DiscoveredService {
        uuid: uuid(id),
        characteristics: chars
            .iter()
            .map(|(id, properties)| Characteristic {
                uuid: uuid(id),
                properties: *properties,
            })
            .collect(),
    }
}

const FSC: &str = "49535343-FE7D-4AE5-8FA9-9FAFD205E455";
const FSC_WRITE: &str = "49535343-8841-43F4-A8D4-ECBE34729BB3";
const FSC_NOTIFY: &str = "49535343-1E4D-4BD9-BA61-23C647249616";
const FSC_COMBINED: &str = "49535343-ACA3-481C-91EC-D85E28A60318";

#[test]
fn auto_uses_profile_priority_then_the_first_non_system_writable_service(
) -> allblue_core::Result<()> {
    let ep = BleEndpoint::new("one");
    let mut services: Vec<_> = ["1800", "1801", "180A", "180F"]
        .iter()
        .map(|s| service(s, &[("1000", 8)]))
        .collect();
    assert_eq!(
        resolve_gatt_profile(&services, &ep).err().map(|e| e.code()),
        Some(ErrorCode::NotFound)
    );
    services.push(service("2222", &[("3333", 8)]));
    services.push(service(
        "6E400001-B5A3-F393-E0A9-E50E24DCCA9E",
        &[
            ("6E400002-B5A3-F393-E0A9-E50E24DCCA9E", 4),
            ("6E400003-B5A3-F393-E0A9-E50E24DCCA9E", 16),
        ],
    ));
    services.push(service(FSC, &[(FSC_NOTIFY, 16), (FSC_WRITE, 4)]));
    services.push(service("ff00", &[("ff01", 16), ("ff02", 4), ("ff03", 16)]));
    for n in (5..=8).rev() {
        let p = resolve_gatt_profile(&services[..n], &ep)?;
        assert_eq!(p.service_uuid, services[n - 1].uuid);
        assert_eq!(
            p.write_mode,
            if n == 8 {
                WriteMode::IvtFf03
            } else {
                WriteMode::Chunked
            }
        );
        if n == 5 {
            assert!(p.notify_uuid.is_none());
        }
    }
    Ok(())
}

#[test]
fn fsc_prefers_split_characteristics_and_accepts_combined_indications() -> allblue_core::Result<()>
{
    let mut ep = BleEndpoint::new("one");
    ep.profile = BleProfile::FscUart;
    let combined = (FSC_COMBINED, 8 | 32);
    let p = resolve_gatt_profile(
        &[service(FSC, &[combined, (FSC_WRITE, 12), (FSC_NOTIFY, 16)])],
        &ep,
    )?;
    assert_eq!(p.write_uuid, uuid(FSC_WRITE));
    assert_eq!(p.notify_uuid, Some(uuid(FSC_NOTIFY)));
    assert_eq!(p.write_property, WritePropertyMode::WithoutResponse);
    let p = resolve_gatt_profile(&[service(FSC, &[combined])], &ep)?;
    assert_eq!(p.write_uuid, uuid(FSC_COMBINED));
    assert_eq!(p.notify_uuid, Some(p.write_uuid));
    assert_eq!(p.write_property, WritePropertyMode::WithResponse);
    Ok(())
}

#[test]
fn custom_requires_characteristics_and_properties_in_the_same_service() {
    let mut ep = BleEndpoint::new("one");
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: uuid("00001234-0000-1000-8000-00805f9b34fb"),
        write_uuid: uuid("1235"),
        notify_uuid: Some(uuid("1236")),
        flow_uuid: None,
        write_property: WritePropertyMode::WithResponse,
    });
    let incomplete = service("1234", &[("1235", 8)]);
    let other = service("0100", &[("1236", 16)]);
    let wrong = service("1234", &[("1235", 4), ("1236", 16)]);
    assert_eq!(
        resolve_gatt_profile(&[incomplete, other, wrong], &ep)
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::NotFound)
    );
    assert!(resolve_gatt_profile(&[service("1234", &[("1235", 8), ("1236", 32)])], &ep).is_ok());
}

#[test]
fn stable_discriminants_and_normalized_uuids() {
    assert_eq!(
        [
            BleProfile::Auto as i32,
            BleProfile::IvtFf00 as i32,
            BleProfile::FscUart as i32,
            BleProfile::Custom as i32
        ],
        [0, 1, 2, 1000]
    );
    assert_eq!(uuid("fF03"), uuid("0000ff03"));
    assert_eq!(
        uuid("12345678").to_string(),
        "12345678-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(uuid("fF03"), uuid("0000FF03-0000-1000-8000-00805F9B34FB"));
    for malformed in [
        "ff0",
        "+123",
        "gg03",
        "0000ff030000-1000-8000-00805f9b34fb-",
    ] {
        assert!(malformed.parse::<Uuid>().is_err());
    }
}

#[test]
fn ff00_without_ff03_downgrades_ivt_ff03_but_preserves_single_packet() -> allblue_core::Result<()> {
    let services = [service("ff00", &[("ff01", 16), ("ff02", 4)])];
    for profile in [BleProfile::Auto, BleProfile::IvtFf00] {
        let mut default_ep = BleEndpoint::new("one");
        default_ep.profile = profile;
        default_ep.channel.write_mode = WriteMode::Default;
        assert_eq!(
            resolve_gatt_profile(&services, &default_ep)?.write_mode,
            WriteMode::Chunked
        );

        let mut ff03_ep = BleEndpoint::new("one");
        ff03_ep.profile = profile;
        ff03_ep.channel.write_mode = WriteMode::IvtFf03;
        assert_eq!(
            resolve_gatt_profile(&services, &ff03_ep)?.write_mode,
            WriteMode::Chunked
        );

        let mut single_ep = BleEndpoint::new("one");
        single_ep.profile = profile;
        single_ep.channel.write_mode = WriteMode::SinglePacket;
        assert_eq!(
            resolve_gatt_profile(&services, &single_ep)?.write_mode,
            WriteMode::SinglePacket
        );
    }
    Ok(())
}

#[test]
fn service_only_selection_stays_within_the_requested_service() -> allblue_core::Result<()> {
    let target = "b2870001-21b2-43a0-8828-99f04400a108";
    for profile in [BleProfile::Auto, BleProfile::Custom] {
        let mut ep = BleEndpoint::new("one");
        ep.profile = profile;
        ep.service_uuid = Some(uuid(target));
        let services = [
            service("2222", &[("3333", 8)]),
            service(target, &[("1111", 32), ("1112", 4)]),
        ];
        let p = resolve_gatt_profile(&services, &ep)?;
        assert_eq!(
            (p.service_uuid, p.write_uuid, p.notify_uuid),
            (uuid(target), uuid("1112"), Some(uuid("1111")))
        );
        assert!(
            matches!(resolve_gatt_profile(&services[..1], &ep), Err(e) if e.code() == ErrorCode::NotFound)
        );
    }
    Ok(())
}
