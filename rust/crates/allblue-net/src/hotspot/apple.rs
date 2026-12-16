#[cfg(target_os = "macos")]
#[path = "macos_radio.rs"]
mod platform;
#[cfg(not(target_os = "macos"))]
#[path = "ios_radio.rs"]
mod platform;
#[cfg(not(target_os = "macos"))]
pub(super) use platform::remove;
pub(super) use platform::{associate, connect, current, matching, scan};

pub(super) fn selected(
    original: &super::WifiHotspotInfo,
    cancel: &super::WifiJoinCancellation,
) -> allblue_core::Result<Option<super::WifiHotspotInfo>> {
    objc2::rc::autoreleasepool(|_| platform::selected(original, cancel))
}
