#![forbid(unsafe_code)]

mod adapter;
mod address;
mod connection;
mod scan;
mod wait;

pub use adapter::{default_backend, WindowsWinrtBackend};
