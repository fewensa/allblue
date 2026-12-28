mod abi;
mod accessory;
mod activity;
#[cfg(target_os = "android")]
mod android;
mod ble_capability;
mod boundary;
mod callback;
mod channel;
mod custom;
mod dart;
mod device;
mod discovery;
mod flow;
mod net;
mod net_abi;
mod process_network;
mod transport;
mod usb_hotplug;
mod watch;
mod wifi;

#[cfg(test)]
#[path = "../tests/unit/device_ownership.rs"]
mod device_ownership;
#[cfg(test)]
#[path = "../tests/unit/discovery_regression.rs"]
mod discovery_regression;

#[cfg(target_env = "ohos")]
mod dart_ports;

#[cfg(any(test, target_env = "ohos"))]
mod ohos;
