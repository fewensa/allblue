pub mod mock;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod unix_termios;
#[cfg(windows)]
pub mod windows_com;

pub use crate::driver::{SerialBackend, SerialConnection, SerialPortIo};
pub use mock::MockSerialBackend;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix_termios::UnixTermiosBackend;
#[cfg(windows)]
pub use windows_com::WindowsComBackend;
