#[cfg(target_os = "linux")]
mod bluez_gatt;
#[cfg(target_os = "linux")]
mod bluez_profile;
#[cfg(target_os = "linux")]
pub mod linux_uhid;
#[cfg(target_os = "linux")]
pub mod linux_usbip_server;
#[cfg(target_os = "linux")]
pub mod linux_vhci_bluez;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod unix_pty;
#[cfg(target_os = "linux")]
mod usbip_peripheral;
#[cfg(target_os = "linux")]
mod usbip_wire;
#[cfg(windows)]
pub mod windows_overlapped;
