#![forbid(unsafe_code)]

use crate::{
    Advertisement, BleDetail, Characteristic, DiscoveredService, NotificationHandler, ScanSink,
    Uuid,
};
use allblue_core::{DisconnectKind, DisconnectReason, Error, ErrorCode, InboundSink, Result};
use std::{
    collections::HashMap,
    fmt::Write,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
    },
    time::Instant,
};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn disconnected() -> Error {
    Error::new(ErrorCode::Disconnected, "Bluetooth peripheral disconnected")
}

#[cold]
#[inline(never)]
fn callback_error(code: ErrorCode, prefix: &str, status: i32) -> Error {
    let mut message = String::with_capacity(prefix.len() + 12);
    message.push_str(prefix);
    let _ = write!(message, "{status})");
    Error::new(code, message).with_os_error(status)
}

pub(crate) fn decode_error_code(code: i32) -> ErrorCode {
    match code {
        -1 => ErrorCode::InvalidArg,
        -2 => ErrorCode::NotFound,
        -3 => ErrorCode::Permission,
        -4 => ErrorCode::Timeout,
        -5 => ErrorCode::Disconnected,
        -6 => ErrorCode::PacketTooBig,
        -7 => ErrorCode::Unsupported,
        -8 => ErrorCode::Busy,
        -9 => ErrorCode::Io,
        -11 => ErrorCode::Cancelled,
        _ => ErrorCode::Internal,
    }
}

pub(crate) fn parse_bridge_error(encoded: &str) -> Error {
    if let Some((raw_code, message)) = encoded.split_once(':') {
        if let Ok(code) = raw_code.trim().parse::<i32>() {
            let text = if message.is_empty() {
                "Android Bluetooth bridge error"
            } else {
                message
            };
            return Error::new(decode_error_code(code), text);
        }
    }
    Error::new(ErrorCode::Io, encoded)
}

pub(crate) fn normalize_android_address(address: &str) -> String {
    let trimmed = address.trim();
    if trimmed.len() == 17 && trimmed.as_bytes()[2] == b'-' {
        return trimmed.replace('-', ":").to_ascii_uppercase();
    }
    trimmed.to_ascii_uppercase()
}

pub(crate) fn decode_connected_devices(entries: &[String]) -> Result<Vec<Advertisement>> {
    let Some(header) = entries.first() else {
        return Ok(Vec::new());
    };
    if !header.is_empty() {
        return Err(parse_bridge_error(header));
    }
    let mut out = Vec::new();
    for pair in entries[1..].chunks_exact(2) {
        if pair[0].is_empty() {
            continue;
        }
        let name = allblue_core::device_text(&pair[1]).map(str::to_owned);
        out.push(Advertisement {
            id: pair[0].clone(),
            name,
            detail: BleDetail {
                address: Some(pair[0].clone()),
                rssi: 0,
                connectable: true,
                service_uuids: Vec::new(),
                manufacturer_data: Vec::new(),
                ..Default::default()
            },
        });
    }
    Ok(out)
}

pub(crate) fn build_advertisement(
    address: String,
    name: String,
    rssi: i16,
    connectable: bool,
    service_uuids: Vec<String>,
    manufacturer_data: Vec<(u16, Vec<u8>)>,
) -> Advertisement {
    let normalized_uuids = service_uuids
        .into_iter()
        .filter_map(|s| s.parse::<Uuid>().ok())
        .map(|u| u.to_string())
        .collect();
    Advertisement {
        id: address.clone(),
        name: allblue_core::sanitize_device_text(name),
        detail: BleDetail {
            address: Some(address),
            rssi,
            connectable,
            service_uuids: normalized_uuids,
            manufacturer_data,
            ..Default::default()
        },
    }
}

pub(crate) fn decode_services(
    service_uuids: &[String],
    service_char_counts: &[i32],
    char_uuids: &[String],
    char_properties: &[i32],
) -> Vec<DiscoveredService> {
    let mut services = Vec::with_capacity(service_uuids.len());
    let mut cursor = 0usize;
    for (svc_str, &raw_count) in service_uuids.iter().zip(service_char_counts.iter()) {
        let count = usize::try_from(raw_count).unwrap_or(0);
        let end = cursor
            .saturating_add(count)
            .min(char_uuids.len())
            .min(char_properties.len());
        if let Ok(svc_uuid) = svc_str.parse::<Uuid>() {
            let mut characteristics = Vec::with_capacity(end.saturating_sub(cursor));
            for i in cursor..end {
                if let Ok(char_uuid) = char_uuids[i].parse::<Uuid>() {
                    characteristics.push(Characteristic {
                        uuid: char_uuid,
                        properties: (char_properties[i] & 0xff) as u8,
                    });
                }
            }
            services.push(DiscoveredService {
                uuid: svc_uuid,
                characteristics,
            });
        }
        cursor = end;
    }
    services
}

/// Thread-safe handle table storing weak references so late JNI callbacks after close are no-ops.
pub(crate) struct HandleRegistry<T> {
    next_id: AtomicU64,
    entries: Mutex<HashMap<u64, Weak<T>>>,
}

impl<T> HandleRegistry<T> {
    pub(crate) fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn insert(&self, item: &Arc<T>) -> u64 {
        let handle = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut map = lock(&self.entries);
        map.retain(|_, weak| weak.strong_count() > 0);
        map.insert(handle, Arc::downgrade(item));
        handle
    }

    pub(crate) fn get(&self, handle: u64) -> Option<Arc<T>> {
        lock(&self.entries).get(&handle).and_then(Weak::upgrade)
    }

    pub(crate) fn remove(&self, handle: u64) {
        lock(&self.entries).remove(&handle);
    }
}

pub(crate) fn scan_registry() -> &'static HandleRegistry<ScanState> {
    static REGISTRY: OnceLock<HandleRegistry<ScanState>> = OnceLock::new();
    REGISTRY.get_or_init(HandleRegistry::new)
}

pub(crate) fn session_registry() -> &'static HandleRegistry<BleSessionState> {
    static REGISTRY: OnceLock<HandleRegistry<BleSessionState>> = OnceLock::new();
    REGISTRY.get_or_init(HandleRegistry::new)
}

type Delivery = Box<dyn FnOnce() + Send>;

fn spawn_delivery_thread(name: &str) -> Result<mpsc::Sender<Delivery>> {
    let (tx, rx) = mpsc::channel::<Delivery>();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            for task in rx {
                task();
            }
        })
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    Ok(tx)
}

pub(crate) struct ScanState {
    sink: Mutex<Option<Arc<dyn ScanSink>>>,
    delivery: mpsc::Sender<Delivery>,
}

impl ScanState {
    pub(crate) fn new(sink: Arc<dyn ScanSink>) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            sink: Mutex::new(Some(sink)),
            delivery: spawn_delivery_thread("ble-android-scan")?,
        }))
    }

    pub(crate) fn on_result(&self, ad: Advertisement) {
        if let Some(sink) = lock(&self.sink).clone() {
            let _ = self.delivery.send(Box::new(move || sink.advertisement(ad)));
        }
    }

    pub(crate) fn on_failed(&self, error_code: i32) {
        if let Some(sink) = lock(&self.sink).take() {
            let err = callback_error(ErrorCode::Io, "Android BLE scan failed (code ", error_code);
            let _ = self.delivery.send(Box::new(move || sink.report_error(err)));
        }
    }

    pub(crate) fn stop(&self) {
        lock(&self.sink).take();
    }
}

#[derive(Default)]
pub(crate) struct Pending {
    pub closed: Option<Error>,
    pub connected: Option<Result<Vec<DiscoveredService>>>,
    pub subscription: Option<Result<()>>,
    pub write: Option<Result<()>>,
    pub rssi: Option<Result<i16>>,
    pub read: Option<std::sync::mpsc::Sender<Result<Vec<u8>>>>,
    pub handlers: HashMap<(Uuid, Uuid), NotificationHandler>,
    pub sink: Option<Arc<dyn InboundSink>>,
}

pub(crate) struct BleSessionState {
    pub pending: Mutex<Pending>,
    pub ready: AtomicBool,
    pub mtu: AtomicUsize,
    pub observed_mtu: AtomicUsize,
    changed: Condvar,
    delivery: mpsc::Sender<Delivery>,
}

impl BleSessionState {
    pub(crate) fn new() -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            pending: Mutex::new(Pending::default()),
            ready: AtomicBool::new(true),
            mtu: AtomicUsize::new(23),
            observed_mtu: AtomicUsize::new(0),
            changed: Condvar::new(),
            delivery: spawn_delivery_thread("ble-android-gatt")?,
        }))
    }

    pub(crate) fn wait<T>(
        &self,
        deadline: Option<Instant>,
        mut take: impl FnMut(&mut Pending) -> Option<Result<T>>,
    ) -> Result<T> {
        let mut p = lock(&self.pending);
        loop {
            if let Some(err) = &p.closed {
                return Err(err.clone());
            }
            if let Some(result) = take(&mut p) {
                return result;
            }
            p = match deadline {
                Some(end) => {
                    let remaining = end.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(Error::new(
                            ErrorCode::Timeout,
                            "Android BLE GATT operation timed out",
                        ));
                    }
                    self.changed
                        .wait_timeout(p, remaining)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => self.changed.wait(p).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    pub(crate) fn on_connected(&self, mtu: usize, services: Vec<DiscoveredService>) {
        self.mtu.store(mtu.max(23), Ordering::Release);
        self.ready.store(true, Ordering::Release);
        let mut p = lock(&self.pending);
        if p.closed.is_none() {
            p.connected = Some(Ok(services));
            self.changed.notify_all();
        }
    }

    pub(crate) fn on_connect_failed(&self, error_code: i32, message: String) {
        let err = Error::new(
            decode_error_code(error_code),
            if message.is_empty() {
                "Android BLE GATT connection failed".into()
            } else {
                message
            },
        );
        let mut p = lock(&self.pending);
        if p.closed.is_none() {
            p.connected = Some(Err(err.clone()));
            self.changed.notify_all();
        }
        drop(p);
        self.fail(err);
    }

    pub(crate) fn on_disconnected(&self, status: i32) {
        let err = if status == 0 {
            disconnected()
        } else {
            callback_error(
                ErrorCode::Disconnected,
                "BLE peripheral disconnected (status ",
                status,
            )
        };
        let mut reason = DisconnectReason::new(DisconnectKind::BluetoothLinkLost);
        if status != 0 {
            reason = reason.with_error(err.clone());
        }
        self.close(err, reason);
    }

    pub(crate) fn on_mtu_changed(&self, mtu: usize) {
        self.observed_mtu.store(mtu, Ordering::Release);
        self.mtu.store(mtu.max(23), Ordering::Release);
    }

    pub(crate) fn on_subscribe_complete(&self, status: i32) {
        let result = if status == 0 {
            Ok(())
        } else {
            Err(callback_error(
                if status < 0 {
                    decode_error_code(status)
                } else {
                    ErrorCode::Io
                },
                "GATT CCCD write failed (status ",
                status,
            ))
        };
        let mut p = lock(&self.pending);
        if p.closed.is_none() {
            p.subscription = Some(result);
            self.changed.notify_all();
        }
    }

    pub(crate) fn on_notification(&self, service: Uuid, characteristic: Uuid, bytes: Vec<u8>) {
        let handler = lock(&self.pending)
            .handlers
            .get(&(service, characteristic))
            .cloned();
        if let Some(handler) = handler {
            let _ = self.delivery.send(Box::new(move || handler(&bytes)));
        }
    }

    pub(crate) fn on_write_complete(&self, status: i32) {
        let result = if status == 0 {
            Ok(())
        } else {
            Err(callback_error(
                if status < 0 {
                    decode_error_code(status)
                } else {
                    ErrorCode::Io
                },
                "GATT characteristic write failed (status ",
                status,
            ))
        };
        let mut p = lock(&self.pending);
        if p.closed.is_none() {
            p.write = Some(result);
            self.changed.notify_all();
        }
    }

    pub(crate) fn on_write_ready(&self) {
        self.ready.store(true, Ordering::Release);
        let sink = lock(&self.pending).sink.clone();
        if let Some(sink) = sink {
            let _ = self
                .delivery
                .send(Box::new(move || sink.notify_write_ready()));
        }
        self.changed.notify_all();
    }

    pub(crate) fn on_rssi_read(&self, rssi: i16, status: i32) {
        let result = if status == 0 {
            Ok(rssi)
        } else {
            Err(callback_error(
                ErrorCode::Io,
                "GATT RSSI read failed (status ",
                status,
            ))
        };
        let mut p = lock(&self.pending);
        if p.closed.is_none() {
            p.rssi = Some(result);
            self.changed.notify_all();
        }
    }

    pub(crate) fn fail(&self, error: Error) {
        let reason =
            DisconnectReason::new(DisconnectKind::TransportError).with_error(error.clone());
        self.close(error, reason);
    }

    pub(crate) fn close(&self, error: Error, reason: DisconnectReason) {
        let mut p = lock(&self.pending);
        if p.closed.is_some() {
            return;
        }
        if let Some(reader) = p.read.take() {
            let _ = reader.send(Err(error.clone()));
        }
        p.closed = Some(error);
        p.handlers.clear();
        self.ready.store(false, Ordering::Release);
        if let Some(sink) = p.sink.take() {
            let _ = self
                .delivery
                .send(Box::new(move || sink.disconnect(reason)));
        }
        self.changed.notify_all();
    }
}
