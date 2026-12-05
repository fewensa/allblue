#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_vendor = "apple")]
mod apple;
mod lease;
#[cfg(target_os = "linux")]
mod linux;
pub use lease::{acquire, acquire_with_control, association_ready, HotspotLease};
mod types;
mod watch;
pub use watch::{WifiHotspotState, WifiHotspotStateWatch};
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_vendor = "apple")]
use apple as platform;
#[cfg(target_os = "linux")]
use linux as platform;
pub use types::*;
#[cfg(windows)]
use windows as platform;
