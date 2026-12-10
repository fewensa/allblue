#[cfg(target_os = "android")]
mod android_tty;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
pub mod android_usb_serial;
pub mod mock;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android"
))]
pub mod unix_termios;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android",
    target_env = "ohos",
    test
))]
pub mod usb_chips;
#[cfg(windows)]
pub mod windows_com;

pub use crate::driver::{SerialBackend, SerialConnection, SerialPortIo};
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
pub use android_usb_serial::AndroidUsbSerialBackend;
pub use mock::MockSerialBackend;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android"
))]
pub use unix_termios::UnixTermiosBackend;
#[cfg(windows)]
pub use windows_com::WindowsComBackend;

#[cfg(any(
    target_os = "android",
    all(target_os = "linux", not(target_env = "ohos"))
))]
pub use crate::driver::serial_backend;

#[cfg(any(test, target_env = "ohos"))]
pub mod ohos;
