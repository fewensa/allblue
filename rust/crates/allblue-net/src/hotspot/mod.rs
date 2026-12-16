#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(any(test, all(target_vendor = "apple", not(target_os = "macos"))))]
mod ios_apply;
#[cfg(any(test, all(target_vendor = "apple", not(target_os = "macos"))))]
mod ios_ownership;
mod lease;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod linux;
#[cfg(any(test, target_os = "macos"))]
mod macos_association;
pub use lease::{acquire, acquire_with_control, association_ready, HotspotLease};
mod types;
mod watch;
pub use watch::{WifiHotspotState, WifiHotspotStateWatch};
#[cfg(windows)]
mod windows;
#[cfg(any(test, windows))]
mod windows_join;

#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_vendor = "apple")]
use apple as platform;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use linux as platform;
pub use types::*;
#[cfg(windows)]
use windows as platform;

#[cfg(any(all(test, unix), target_env = "ohos"))]
pub(crate) mod ohos;
#[cfg(target_env = "ohos")]
use ohos as platform;
