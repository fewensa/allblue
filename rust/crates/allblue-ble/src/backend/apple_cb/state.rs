#![forbid(unsafe_code)]

use super::manufacturer::split_manufacturer;
use super::native::{Event, Peripheral, Service};
use crate::{Advertisement, BleDetail, NotificationHandler, ScanSink, Uuid};
use allblue_core::{DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Condvar, Mutex, MutexGuard,
    },
    time::Instant,
};

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub(super) fn disconnected() -> Error {
    Error::new(ErrorCode::Disconnected, "Bluetooth peripheral disconnected")
}
pub(super) fn advertisement(p: Peripheral) -> Advertisement {
    Advertisement {
        id: p.id,
        name: p.name.and_then(allblue_core::sanitize_device_text),
        detail: BleDetail {
            address: None,
            local_name: p.local_name.and_then(allblue_core::sanitize_device_text),
            tx_power_level: p.tx_power_level,
            service_data: p.service_data,
            rssi: p.rssi,
            connectable: p.connectable,
            service_uuids: p
                .services
                .iter()
                .filter_map(|s| s.parse::<Uuid>().ok())
                .map(|u| u.to_string())
                .collect(),
            manufacturer_data: p
                .manufacturer
                .as_deref()
                .and_then(split_manufacturer)
                .into_iter()
                .collect(),
        },
    }
}

#[derive(Default)]
pub(super) struct Pending {
    pub powered: bool,
    pub closed: Option<Error>,
    pub connected: Option<Result<()>>,
    pub services: Option<Result<Vec<Service>>>,
    pub subscription: Option<Result<()>>,
    pub rssi: Option<Result<i16>>,
    pub handlers: HashMap<usize, NotificationHandler>,
    pub sink: Option<Arc<dyn InboundSink>>,
    pub scan: Option<Arc<dyn ScanSink>>,
}

type Delivery = Box<dyn FnOnce() + Send>;

pub(super) struct State {
    pub pending: Mutex<Pending>,
    pub ready: AtomicBool,
    changed: Condvar,
    delivery: mpsc::Sender<Delivery>,
}
impl State {
    pub fn new(scan: Option<Arc<dyn ScanSink>>) -> Result<Arc<Self>> {
        let (delivery, rx) = mpsc::channel::<Delivery>();
        // User callbacks may call back into the backend. Run them off the native delegate queue.
        std::thread::Builder::new()
            .name("ble-delivery".into())
            .spawn(move || {
                for deliver in rx {
                    deliver();
                }
            })
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Arc::new(Self {
            pending: Mutex::new(Pending {
                scan,
                ..Default::default()
            }),
            ready: AtomicBool::new(true),
            changed: Condvar::new(),
            delivery,
        }))
    }
    pub fn wait<T>(
        &self,
        end: Option<Instant>,
        mut take: impl FnMut(&mut Pending) -> Option<Result<T>>,
    ) -> Result<T> {
        let mut p = lock(&self.pending);
        loop {
            if let Some(e) = &p.closed {
                return Err(e.clone());
            }
            if let Some(r) = take(&mut p) {
                return r;
            }
            p = match end {
                Some(end) => {
                    let time = end.saturating_duration_since(Instant::now());
                    if time.is_zero() {
                        return Err(Error::new(
                            ErrorCode::Timeout,
                            "Bluetooth operation timed out",
                        ));
                    }
                    self.changed
                        .wait_timeout(p, time)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => self.changed.wait(p).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }
    fn deliver(&self, f: impl FnOnce() + Send + 'static) {
        let _ = self.delivery.send(Box::new(f));
    }
    pub fn close(&self, error: Error, reason: DisconnectReason) {
        let mut p = lock(&self.pending);
        if p.closed.is_some() {
            return;
        }
        p.closed = Some(error.clone());
        p.handlers.clear();
        if let Some(s) = p.sink.take() {
            self.deliver(move || s.disconnect(reason));
        }
        if let Some(s) = p.scan.take() {
            self.deliver(move || s.report_error(error));
        }
        self.changed.notify_all();
    }
    pub fn event(&self, event: Event) {
        match event {
            Event::Power(Err(e)) => {
                let reason =
                    DisconnectReason::new(DisconnectKind::TransportError).with_error(e.clone());
                return self.close(e, reason);
            }
            Event::Disconnected(error) => {
                let mut reason = DisconnectReason::new(DisconnectKind::BluetoothLinkLost);
                reason.error = error.clone();
                return self.close(error.unwrap_or_else(disconnected), reason);
            }
            _ => {}
        }
        let mut p = lock(&self.pending);
        if p.closed.is_some() {
            return;
        }
        match event {
            Event::Power(Ok(())) => p.powered = true,
            Event::Resetting => {
                if p.powered {
                    drop(p);
                    let error = Error::new(ErrorCode::Disconnected, "Bluetooth controller reset");
                    self.close(
                        error.clone(),
                        DisconnectReason::new(DisconnectKind::TransportError).with_error(error),
                    );
                }
                return;
            }
            Event::Connected(r) => p.connected = Some(r),
            Event::Services(r) => p.services = Some(r),
            Event::Subscription(r) => p.subscription = Some(r),
            Event::Rssi(r) => p.rssi = Some(r),
            Event::Ready(value) => {
                self.ready.store(value, Ordering::Release);
                if value {
                    if let Some(s) = p.sink.clone() {
                        self.deliver(move || s.notify_write_ready());
                    }
                }
            }
            Event::Advertisement(peripheral) => {
                if let Some(s) = p.scan.clone() {
                    self.deliver(move || s.advertisement(advertisement(peripheral)));
                }
            }
            Event::Data(i, Ok(bytes)) => {
                if let Some(h) = p.handlers.get(&i).cloned() {
                    self.deliver(move || h(&bytes));
                }
            }
            Event::Data(_, Err(e)) => {
                if let Some(s) = p.sink.clone() {
                    self.deliver(move || s.report_error(e));
                }
            }
            Event::Power(Err(_)) | Event::Disconnected(_) => unreachable!(),
        }
        self.changed.notify_all();
    }
}
