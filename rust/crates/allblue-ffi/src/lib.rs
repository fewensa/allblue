mod abi;
#[cfg(target_os = "android")]
mod android;
mod boundary;
mod callback;
mod channel;
mod custom;
mod device;
mod discovery;
mod flow;
mod transport;
mod watch;

#[cfg(test)]
#[path = "../tests/unit/device_ownership.rs"]
mod device_ownership;

#[cfg(all(target_vendor = "apple", not(panic = "unwind")))]
mod personality;
