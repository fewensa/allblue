use allblue::WriteMode;
use allblue_ble::{
    resolve_gatt_profile, BleEndpoint, BleProfile, Characteristic, DiscoveredService, Uuid,
};

/// Resolve the same discovery snapshot for the Rust and foreign-ABI fixtures.
/// The custom transport then opens with the mode selected by the native resolver.
#[no_mangle]
pub extern "C" fn contract_missing_ff03_mode() -> i32 {
    let service = DiscoveredService {
        uuid: Uuid::assigned(0xff00),
        characteristics: vec![
            Characteristic {
                uuid: Uuid::assigned(0xff01),
                properties: Characteristic::NOTIFY,
            },
            Characteristic {
                uuid: Uuid::assigned(0xff02),
                properties: Characteristic::WRITE_WITHOUT_RESPONSE,
            },
        ],
    };
    let mut endpoint = BleEndpoint::new("contract");
    endpoint.profile = BleProfile::IvtFf00;
    endpoint.channel.write_mode = WriteMode::IvtFf03;
    resolve_gatt_profile(&[service], &endpoint)
        .map(|profile| profile.write_mode as i32)
        .unwrap_or_else(|error| error.code() as i32)
}
