mod adapter;
mod state;

pub use adapter::{default_backend, register_java_vm, AndroidClassic};

#[allow(unsafe_code)]
mod native;

pub(crate) use native::prepare_pairing;
