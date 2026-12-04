mod adapter;
mod state;

pub use adapter::{default_backend, register_java_vm, AndroidJniBackend};

#[allow(unsafe_code)]
mod native;

#[allow(unsafe_code)]
mod tracked_write;
