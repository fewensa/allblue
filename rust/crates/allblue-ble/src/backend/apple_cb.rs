mod adapter;
mod connection;
mod manufacturer;
mod state;

pub use adapter::{default_backend, AppleCbBackend};

#[allow(unsafe_code)]
mod native;

pub use native::interop::{open_native, scan_native, scan_shared, NativeScan};
pub(crate) use native::subscribe_power;
