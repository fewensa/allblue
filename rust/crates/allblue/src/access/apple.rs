use objc2_foundation::{NSBundle, NSString};

#[cfg(all(feature = "net", any(target_os = "ios", target_os = "macos")))]
#[path = "apple/local_network.rs"]
pub(super) mod local_network;

pub(super) fn has_usage(key: &str) -> bool {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str(key))
        .as_deref()
        .and_then(|value| value.downcast_ref::<NSString>())
        .is_some_and(|text| !text.to_string().trim().is_empty())
}

#[cfg(feature = "ble")]
pub(super) fn bluetooth_prerequisite() -> Option<super::AccessStatus> {
    use super::AccessStatus::*;
    use allblue_pal::objc_ext::{bluetooth_authorization, BluetoothAuthorization::*};
    match bluetooth_authorization() {
        Allowed => None,
        Restricted => Some(Denied),
        Undetermined if has_usage("NSBluetoothAlwaysUsageDescription") => Some(RequiresOperation),
        Undetermined => Some(MissingConfiguration),
        Legacy if has_usage("NSBluetoothPeripheralUsageDescription") => Some(RequiresOperation),
        Legacy => Some(Unknown),
        Other => Some(Unknown),
    }
}
