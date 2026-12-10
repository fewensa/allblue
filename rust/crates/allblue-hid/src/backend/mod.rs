#[cfg(target_os = "android")]
pub mod android_hid;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub(crate) mod linux_hidraw;
#[cfg(target_os = "macos")]
pub(crate) mod macos_iohid;
pub mod mock;
#[cfg(windows)]
pub(crate) mod windows_hid;

pub mod custom;
#[cfg(any(windows, target_os = "android", target_env = "ohos"))]
mod polling;
#[cfg(target_os = "android")]
pub(crate) use android_hid as platform;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub(crate) use linux_hidraw as platform;
#[cfg(target_os = "macos")]
pub(crate) use macos_iohid as platform;
#[cfg(windows)]
pub(crate) use windows_hid as platform;
#[cfg(not(any(
    windows,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android",
    target_env = "ohos"
)))]
#[path = "unsupported.rs"]
pub(crate) mod platform;

#[cfg(any(
    windows,
    target_os = "macos",
    target_os = "android",
    target_env = "ohos",
    test
))]
mod framing;

#[cfg(any(test, target_env = "ohos"))]
pub(crate) mod ohos;
#[cfg(target_env = "ohos")]
pub(crate) use ohos as platform;
