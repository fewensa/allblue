#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod bluez_gatt;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod bluez_profile;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod linux_uhid;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod linux_usbip_server;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod linux_vhci_bluez;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
pub mod unix_pty;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod usbip_peripheral;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod usbip_wire;
#[cfg(windows)]
pub mod windows_overlapped;
