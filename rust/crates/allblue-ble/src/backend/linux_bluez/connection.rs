use super::adapter::LinuxBluezBackend;
use super::bus::{self, Options, Props, CHARACTERISTIC, DEVICE};
use super::objects::{self, Table};
use super::socket::{self, Writer};
use super::state::{lock, Link};
use crate::{BleConnection, DiscoveredService, NotificationHandler, Uuid, WritePropertyMode};
use allblue_core::{Error, ErrorCode, InboundSink, Result};
use allblue_pal::unix::OwnedFd;
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::Value;

#[derive(Default)]
struct Resources {
    monitor: Option<bus::Listener>,
    fallback: BTreeMap<String, bus::Listener>,
    readers: BTreeMap<String, JoinHandle<()>>,
    writers: BTreeMap<String, Option<Arc<Writer>>>,
    active_writer: Option<Arc<Writer>>,
}

pub(super) struct GattConnection {
    backend: LinuxBluezBackend,
    bus: Connection,
    device: String,
    table: Table,
    link: Arc<Link>,
    handles: Mutex<Resources>,
    closed: AtomicBool,
}

fn acquire(proxy: &Proxy<'_>, method: &str) -> Result<Option<(OwnedFd, u16)>> {
    match proxy.call::<_, _, (zbus::zvariant::OwnedFd, u16)>(method, &Options::new()) {
        Ok((fd, mtu)) => Ok(Some((fd.into(), mtu))),
        Err(e) if bus::unavailable(&e) => Ok(None),
        Err(e) => Err(bus::error(e)),
    }
}

fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(|| Error::new(ErrorCode::Timeout, "Bluetooth connection timed out"))
}

impl GattConnection {
    pub fn open(backend: &LinuxBluezBackend, id: &str, deadline: Instant) -> Result<Self> {
        let bus = backend.bus(remaining(deadline)?)?;
        let initial = bus::objects(&bus)?;
        let adapter = objects::adapter(&initial)?;
        let (device, props) = objects::device(&initial, &adapter, id)?;
        let connected = objects::flag(props, "Connected");
        let mut connection = Self {
            backend: backend.clone(),
            bus,
            device,
            table: Table::default(),
            link: Arc::new(Link::new()?),
            handles: Mutex::default(),
            closed: AtomicBool::new(false),
        };
        remaining(deadline)?;
        if !connected {
            bus::proxy(&connection.bus, &connection.device, DEVICE)?
                .call::<_, _, ()>("Connect", &())
                .map_err(bus::error)?;
        }

        let (signal_bus, iterator) = bus::listen(backend, remaining(deadline)?, None)?;
        let path = connection.device.clone();
        let state = connection.link.clone();
        lock(&connection.handles).monitor =
            Some(bus::Listener::spawn(signal_bus, iterator, move |m| {
                state.signal(&path, m)
            })?);
        loop {
            let revision = connection.link.revision()?;
            remaining(deadline)?;
            let objects = bus::objects(&connection.bus)?;
            let (_, props) = objects::device(&objects, &adapter, &connection.device)?;
            if !objects::flag(props, "Connected") {
                return Err(Error::disconnected());
            }
            if objects::flag(props, "ServicesResolved") {
                connection.table = Table::from_objects(&objects, &connection.device);
                connection.link.revision()?;
                return Ok(connection);
            }
            connection.link.wait(revision, deadline)?;
        }
    }

    fn listen_value(&self, path: &str, handler: NotificationHandler) -> Result<bus::Listener> {
        let (bus, iterator) = bus::listen(&self.backend, Duration::from_secs(10), Some(path))?;
        let link = self.link.clone();
        bus::Listener::spawn(bus, iterator, move |message| {
            let Ok(message) = message else {
                link.end(true);
                return;
            };
            if let Ok((iface, mut props, _)) =
                message.body().deserialize::<(String, Props, Vec<String>)>()
            {
                if iface == CHARACTERISTIC {
                    if let Some(bytes) = props
                        .remove("Value")
                        .and_then(|v| Vec::<u8>::try_from(v).ok())
                    {
                        handler(&bytes);
                    }
                }
            }
        })
    }
}

impl BleConnection for GattConnection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        self.link.revision()?;
        Ok(self.table.services.clone())
    }

    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        self.link.attach(sink)
    }

    fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        handler: NotificationHandler,
    ) -> Result<()> {
        let path = self.table.path(service, characteristic)?;
        let proxy = bus::proxy(&self.bus, path, CHARACTERISTIC)?;
        let mut handles = lock(&self.handles);
        self.link.revision()?;
        if handles.readers.contains_key(path) || handles.fallback.contains_key(path) {
            return Err(Error::new(
                ErrorCode::Busy,
                "GATT notifications already enabled",
            ));
        }
        if let Some((fd, mtu)) = acquire(&proxy, "AcquireNotify")? {
            self.link.update_mtu(mtu);
            let worker = socket::receive(fd, mtu, self.link.clone(), handler)?;
            handles.readers.insert(path.to_owned(), worker);
        } else {
            let listener = self.listen_value(path, handler)?;
            if let Err(e) = proxy.call::<_, _, ()>("StartNotify", &()) {
                drop(handles);
                drop(listener);
                return Err(bus::error(e));
            }
            handles.fallback.insert(path.to_owned(), listener);
        }
        Ok(())
    }

    fn negotiated_mtu(&self) -> usize {
        self.link.mtu.load(Ordering::Acquire)
    }

    fn read_rssi(&self) -> Result<i16> {
        self.link.revision()?;
        bus::proxy(&self.bus, &self.device, DEVICE)?
            .get_property("RSSI")
            .map_err(bus::error)
    }

    fn is_write_ready(&self) -> bool {
        let writer = lock(&self.handles).active_writer.clone();
        self.link.revision().is_ok() && writer.is_none_or(|w| w.ready(&self.link))
    }

    fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        packet: &[u8],
    ) -> Result<usize> {
        self.link.revision()?;
        let path = self.table.path(service, characteristic)?;
        let mode = if property == WritePropertyMode::WithResponse {
            "request"
        } else {
            "command"
        };
        if mode == "command" {
            let mut handles = lock(&self.handles);
            self.link.revision()?;
            let writer = if let Some(cached) = handles.writers.get(path) {
                cached.clone()
            } else {
                let proxy = bus::proxy(&self.bus, path, CHARACTERISTIC)?;
                let writer = acquire(&proxy, "AcquireWrite")?
                    .map(|(fd, mtu)| {
                        self.link.update_mtu(mtu);
                        Writer::new(fd, self.link.clone()).map(Arc::new)
                    })
                    .transpose()?;
                handles.writers.insert(path.to_owned(), writer.clone());
                writer
            };
            handles.active_writer.clone_from(&writer);
            drop(handles);
            if let Some(writer) = writer {
                return writer.write(&self.link, packet);
            }
        } else {
            // BlueZ locks WriteValue for as long as this client owns an acquired socket.
            let previous = {
                let mut handles = lock(&self.handles);
                handles.active_writer = None;
                handles.writers.remove(path).flatten()
            };
            if let Some(writer) = previous {
                writer.release();
            }
        }
        bus::proxy(&self.bus, path, CHARACTERISTIC)?
            .call::<_, _, ()>(
                "WriteValue",
                &(packet, Options::from([("type", Value::from(mode))])),
            )
            .map_err(bus::error)?;
        Ok(packet.len())
    }

    fn close(&self) -> Result<()> {
        if self.closed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        self.link.end(false);
        let handles = std::mem::take(&mut *lock(&self.handles));
        drop(handles.writers);
        drop(handles.active_writer);
        let mut result = Ok(());
        for (path, listener) in handles.fallback {
            let stop = bus::proxy(&self.bus, &path, CHARACTERISTIC)
                .and_then(|p| p.call::<_, _, ()>("StopNotify", &()).map_err(bus::error));
            result = result.and(stop);
            drop(listener);
        }
        for worker in handles.readers.into_values() {
            bus::join(worker);
        }
        drop(handles.monitor);
        let disconnect = bus::proxy(&self.bus, &self.device, DEVICE)
            .and_then(|p| p.call::<_, _, ()>("Disconnect", &()).map_err(bus::error));
        result.and(disconnect)
    }
}

impl Drop for GattConnection {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
