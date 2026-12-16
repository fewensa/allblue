#![forbid(unsafe_code)]

mod adapter;
mod address;
mod connection;
mod observation;
mod scan;
mod wait;

pub use adapter::{default_backend, WindowsWinrtBackend};
pub(crate) use observation::watch_adapter_state;
