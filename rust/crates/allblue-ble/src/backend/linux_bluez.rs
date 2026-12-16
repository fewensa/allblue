mod adapter;
mod bus;
mod connection;
mod discovery;
mod objects;
mod socket;
mod state;

pub(crate) use adapter::watch_adapter_state;
pub use adapter::{default_backend, LinuxBluezBackend};
