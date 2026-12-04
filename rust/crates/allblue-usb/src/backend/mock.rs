#![forbid(unsafe_code)]

use crate::{
    config::{select_endpoints, BulkEndpoints, UsbInterface},
    discovery::device,
    UsbConnection, UsbDetail, UsbEndpoint, UsbTransportBackend,
};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, Weak},
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct Peripheral {
    detail: UsbDetail,
    configuration: u8,
    kernel_attached: bool,
    interfaces: Vec<UsbInterface>,
    connections: Vec<Weak<Loopback>>,
}

impl Peripheral {
    fn describe(&self, id: &str) -> ALLBlueDevice {
        device(id.into(), None, self.detail.clone())
    }
}

#[derive(Default)]
struct Bus {
    peripherals: BTreeMap<String, Peripheral>,
    scans: BTreeMap<u64, Arc<dyn DiscoverySink>>,
    next_scan: u64,
}

#[derive(Default, Clone)]
pub struct MockUsbBackend {
    bus: Arc<Mutex<Bus>>,
}

impl MockUsbBackend {
    pub fn plug(&self, id: &str, detail: UsbDetail, interfaces: Vec<UsbInterface>) -> Result<()> {
        self.plug_configuration(id, detail, 1, interfaces, false)
    }

    pub fn plug_configuration(
        &self,
        id: &str,
        detail: UsbDetail,
        configuration: u8,
        interfaces: Vec<UsbInterface>,
        kernel_attached: bool,
    ) -> Result<()> {
        let peripheral = Peripheral {
            configuration,
            kernel_attached,
            detail,
            interfaces,
            connections: Vec::new(),
        };
        let device = peripheral.describe(id);
        let scans: Vec<_> = {
            let mut bus = lock(&self.bus);
            if bus.peripherals.contains_key(id) {
                return Err(Error::new(ErrorCode::Busy, "USB device already attached"));
            }
            bus.peripherals.insert(id.into(), peripheral);
            bus.scans.values().cloned().collect()
        };
        for scan in scans {
            scan.push_device(device.clone());
        }
        Ok(())
    }

    pub fn unplug(&self, id: &str) -> Result<()> {
        let peripheral = lock(&self.bus).peripherals.remove(id).ok_or_else(missing)?;
        for connection in peripheral
            .connections
            .into_iter()
            .filter_map(|c| c.upgrade())
        {
            let sink = lock(&connection.sink).take();
            if let Some(sink) = sink {
                crate::driver::device_removed(sink.as_ref(), Error::disconnected());
            }
        }
        Ok(())
    }

    /// Simulate an unsolicited packet independently of channel writes.
    pub fn push(&self, id: &str, data: &[u8]) -> Result<()> {
        let connections = lock(&self.bus)
            .peripherals
            .get(id)
            .ok_or_else(missing)?
            .connections
            .clone();
        for connection in connections.into_iter().filter_map(|c| c.upgrade()) {
            connection.receive(data);
        }
        Ok(())
    }
}

fn missing() -> Error {
    Error::new(ErrorCode::NotFound, "Mock USB device not found")
}

struct Scan {
    bus: Weak<Mutex<Bus>>,
    id: u64,
}
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        if let Some(bus) = self.bus.upgrade() {
            lock(&bus).scans.remove(&self.id);
        }
    }
}

impl UsbTransportBackend for MockUsbBackend {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
        Ok(lock(&self.bus)
            .peripherals
            .iter()
            .map(|(id, p)| p.describe(id))
            .collect())
    }

    fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        let (id, snapshot) = {
            let mut bus = lock(&self.bus);
            let id = bus.next_scan;
            bus.next_scan += 1;
            bus.scans.insert(id, sink.clone());
            let devices: Vec<_> = bus
                .peripherals
                .iter()
                .map(|(id, p)| p.describe(id))
                .collect();
            (id, devices)
        };
        for device in snapshot {
            sink.push_device(device);
        }
        Ok(Box::new(Scan {
            bus: Arc::downgrade(&self.bus),
            id,
        }))
    }

    fn connect(
        &self,
        endpoint: &UsbEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn UsbConnection>> {
        let mut bus = lock(&self.bus);
        let p = bus
            .peripherals
            .iter_mut()
            .find(|(id, p)| {
                endpoint.matches_id(id)
                    && endpoint.matches(
                        p.detail.vid,
                        p.detail.pid,
                        p.detail.serial_number.as_deref(),
                    )
            })
            .map(|(_, p)| p)
            .ok_or_else(missing)?;
        if endpoint
            .configuration_value
            .is_some_and(|value| value != p.configuration)
        {
            return Err(missing());
        }
        let selected = select_endpoints(endpoint, p.interfaces.clone())?;
        if p.kernel_attached && endpoint.detach_kernel_driver == Some(false) {
            return Err(Error::new(
                ErrorCode::Busy,
                "Interface has an attached kernel driver",
            ));
        }
        let connection = Arc::new(Loopback {
            selected,
            sink: Mutex::new(Some(sink)),
        });
        p.connections.retain(|c| c.strong_count() > 0);
        p.connections.push(Arc::downgrade(&connection));
        Ok(connection)
    }
}

struct Loopback {
    selected: BulkEndpoints,
    sink: Mutex<Option<Arc<dyn InboundSink>>>,
}

impl Loopback {
    fn receive(&self, data: &[u8]) {
        let sink = lock(&self.sink).clone();
        if self.selected.input.is_some() {
            if let Some(sink) = sink {
                sink.push_data(data);
            }
        }
    }
}
impl UsbConnection for Loopback {
    fn max_packet_size(&self) -> usize {
        64 * 1024
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        let sink = lock(&self.sink).clone().ok_or_else(Error::disconnected)?;
        if self.selected.input.is_some() {
            sink.push_data(bytes);
        }
        Ok(bytes.len())
    }
    fn close(&self) -> Result<()> {
        lock(&self.sink).take();
        Ok(())
    }
}
