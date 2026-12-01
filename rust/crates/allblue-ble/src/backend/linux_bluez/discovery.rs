use super::adapter::LinuxBluezBackend;
use super::bus::{self, Interfaces, Options, Props, ADAPTER, DEVICE, MANAGER, PROPERTIES};
use super::objects;
use crate::ScanSink;
use allblue_core::{DiscoveryBackend, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::Message;

struct Scan {
    bus: Connection,
    adapter: String,
    listener: Mutex<Option<bus::Listener>>,
}

impl DiscoveryBackend for Scan {
    fn stop(&self) {
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(listener) = listener {
            let _ = bus::proxy(&self.bus, &self.adapter, ADAPTER)
                .and_then(|p| p.call::<_, _, ()>("StopDiscovery", &()).map_err(bus::error));
            drop(listener);
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.stop();
    }
}

type Devices = BTreeMap<String, Props>;

fn update(message: Message, adapter: &str, devices: &mut Devices, sink: &dyn ScanSink) {
    let header = message.header();
    let body = message.body();
    let path = match (
        header.interface().map(|i| i.as_str()),
        header.member().map(|n| n.as_str()),
    ) {
        (Some(MANAGER), Some("InterfacesAdded")) => {
            let Ok((path, mut interfaces)) = body.deserialize::<(OwnedObjectPath, Interfaces)>()
            else {
                return;
            };
            if !objects::child(&path, adapter) {
                return;
            }
            let Some(props) = interfaces.remove(DEVICE) else {
                return;
            };
            let path = path.to_string();
            devices.insert(path.clone(), props);
            path
        }
        (Some(MANAGER), Some("InterfacesRemoved")) => {
            if let Ok((path, interfaces)) = body.deserialize::<(OwnedObjectPath, Vec<String>)>() {
                if interfaces.iter().any(|i| i == DEVICE) {
                    devices.remove(path.as_str());
                }
            }
            return;
        }
        (Some(PROPERTIES), Some("PropertiesChanged")) => {
            let Some(path) = header.path() else { return };
            let Ok((interface, changed, invalid)) =
                body.deserialize::<(String, Props, Vec<String>)>()
            else {
                return;
            };
            if interface != DEVICE {
                return;
            }
            let Some(props) = devices.get_mut(path.as_str()) else {
                return;
            };
            props.extend(changed);
            for name in invalid {
                props.remove(&name);
            }
            path.to_string()
        }
        _ => return,
    };
    sink.advertisement(objects::advertisement(&path, &devices[&path]));
}

pub(super) fn start(
    backend: &LinuxBluezBackend,
    sink: Arc<dyn ScanSink>,
) -> Result<Box<dyn DiscoveryBackend>> {
    let timeout = Duration::from_secs(10);
    let bus = backend.bus(timeout)?;
    let (signal_bus, iterator) = bus::listen(backend, timeout, None)?;
    let objects = bus::objects(&bus)?;
    let adapter = objects::adapter(&objects)?;
    let mut devices: Devices = objects
        .into_iter()
        .filter(|(p, _)| objects::child(p, &adapter))
        .filter_map(|(p, mut i)| Some((p.to_string(), i.remove(DEVICE)?)))
        .collect();
    let proxy = bus::proxy(&bus, &adapter, ADAPTER)?;
    let mut options = Options::from([
        ("Transport", Value::from("le")),
        ("DuplicateData", Value::from(true)),
    ]);
    if let Err(e) = proxy.call::<_, _, ()>("SetDiscoveryFilter", &options) {
        if !bus::unavailable(&e)
            && !matches!(&e,zbus::Error::MethodError(n,..) if n.as_str()=="org.bluez.Error.InvalidArguments" || n.as_str()=="org.freedesktop.DBus.Error.InvalidArgs")
        {
            return Err(bus::error(e));
        }
        options.remove("DuplicateData");
        proxy
            .call::<_, _, ()>("SetDiscoveryFilter", &options)
            .map_err(bus::error)?;
    }
    let scan_adapter = adapter.clone();
    let listener = bus::Listener::spawn(signal_bus, iterator, move |m| match m {
        Ok(msg) => update(msg, &scan_adapter, &mut devices, sink.as_ref()),
        Err(e) => sink.report_error(e),
    })?;
    proxy
        .call::<_, _, ()>("StartDiscovery", &())
        .map_err(bus::error)?;
    drop(proxy);
    Ok(Box::new(Scan {
        bus,
        adapter,
        listener: Mutex::new(Some(listener)),
    }))
}
