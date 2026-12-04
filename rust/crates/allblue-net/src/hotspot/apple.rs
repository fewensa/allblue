#[cfg(target_os = "macos")]
#[path = "macos_radio.rs"]
mod platform;
#[cfg(not(target_os = "macos"))]
#[path = "ios_radio.rs"]
mod platform;
pub(super) use platform::{associate, connect, current, matching, scan, selected};
