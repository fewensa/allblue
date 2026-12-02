use super::adapter::LinuxBluezBackend;
use super::bus::Connection;
use super::bus::Options;
use super::bus::{self, Interfaces, Props, ADAPTER, DEVICE, MANAGER, PROPERTIES};
use super::objects;
use crate::ScanSink;
use allblue_core::{DiscoveryBackend, Result};
use dbus::Message;
use dbus::Path;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
            let _ = self
                .bus
                .call::<_, ()>(&self.adapter, ADAPTER, "StopDiscovery", ());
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
    let path = match (message.interface().as_deref(), message.member().as_deref()) {
        (Some(MANAGER), Some("InterfacesAdded")) => {
            let Ok((path, mut interfaces)) = message.read2::<Path<'_>, Interfaces>() else {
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
            if let Ok((path, interfaces)) = message.read2::<Path<'_>, Vec<String>>() {
                if interfaces.iter().any(|i| i == DEVICE) {
                    devices.remove(&*path);
                }
            }
            return;
        }
        (Some(PROPERTIES), Some("PropertiesChanged")) => {
            let Some(path) = message.path() else { return };
            let Ok((interface, changed, invalid)) = message.read3::<String, Props, Vec<String>>()
            else {
                return;
            };
            if interface != DEVICE {
                return;
            }
            let Some(props) = devices.get_mut(&*path) else {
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
    let proxy = bus.proxy(&adapter);
    if let Err(e) = proxy.method_call::<(), _, _, _>(
        ADAPTER,
        "SetDiscoveryFilter",
        (Options::Discovery { duplicate: true },),
    ) {
        if !bus::unavailable(&e)
            && !matches!(
                e.name(),
                Some("org.bluez.Error.InvalidArguments" | "org.freedesktop.DBus.Error.InvalidArgs")
            )
        {
            return Err(bus::error(e));
        }

        proxy
            .method_call::<(), _, _, _>(
                ADAPTER,
                "SetDiscoveryFilter",
                (Options::Discovery { duplicate: false },),
            )
            .map_err(bus::error)?;
    }
    let scan_adapter = adapter.clone();
    let listener = bus::Listener::spawn(signal_bus, iterator, move |m| match m {
        Ok(msg) => update(msg, &scan_adapter, &mut devices, sink.as_ref()),
        Err(e) => sink.report_error(e),
    })?;
    proxy
        .method_call::<(), _, _, _>(ADAPTER, "StartDiscovery", ())
        .map_err(bus::error)?;

    Ok(Box::new(Scan {
        bus,
        adapter,
        listener: Mutex::new(Some(listener)),
    }))
}
