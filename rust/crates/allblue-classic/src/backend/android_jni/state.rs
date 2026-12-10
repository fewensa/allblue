#![forbid(unsafe_code)]

use crate::{
    config::parse_address, discovery::ScanSink, ClassicDetail, ClassicDevice, Uuid,
    SPP_STANDARD_UUID,
};
use allblue_core::{Error, ErrorCode, Result};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
    },
};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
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
                "Android Bluetooth Classic bridge error"
            } else {
                message
            };
            return Error::new(decode_error_code(code), text);
        }
    }
    Error::new(ErrorCode::Io, encoded)
}

pub(crate) fn canonical_android_address(address: &str) -> Result<String> {
    let octets = parse_address(address)?;
    Ok(format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        octets[0], octets[1], octets[2], octets[3], octets[4], octets[5]
    ))
}

pub(crate) fn filter_spp_uuids(uuids: Vec<String>) -> Vec<String> {
    let spp_text = SPP_STANDARD_UUID.to_string();
    let mut filtered: Vec<String> = uuids
        .into_iter()
        .filter(|raw| {
            let Ok(parsed) = raw.trim().parse::<Uuid>() else {
                return false;
            };
            parsed == SPP_STANDARD_UUID
                || parsed.as_bytes()[4..] != SPP_STANDARD_UUID.as_bytes()[4..]
        })
        .map(|raw| {
            raw.trim()
                .parse::<Uuid>()
                .map(|u| u.to_string())
                .unwrap_or(raw)
        })
        .collect();
    filtered.sort_by_key(|s| !s.eq_ignore_ascii_case(&spp_text));
    filtered
}

pub(crate) fn decode_bonded_devices(entries: &[String]) -> Result<Vec<ClassicDevice>> {
    let Some(header) = entries.first() else {
        return Ok(Vec::new());
    };
    if !header.is_empty() {
        return Err(parse_bridge_error(header));
    }
    let mut devices = Vec::new();
    for triple in entries[1..].chunks_exact(3) {
        if triple[0].is_empty() {
            continue;
        }
        let name = allblue_core::device_text(&triple[1]).map(str::to_owned);
        let raw_uuids = if triple[2].is_empty() {
            Vec::new()
        } else {
            triple[2].split(',').map(str::to_owned).collect()
        };
        devices.push(ClassicDevice {
            id: triple[0].clone(),
            name,
            detail: ClassicDetail {
                class_of_device: None,
                paired: true,
                rssi: None,
                spp_uuids: filter_spp_uuids(raw_uuids),
                mfi_protocols: Vec::new(),
            },
        });
    }
    Ok(devices)
}

pub(crate) fn build_found_device(
    address: String,
    name: String,
    bonded: bool,
    rssi: Option<i16>,
    uuids: Vec<String>,
) -> ClassicDevice {
    ClassicDevice {
        id: address,
        name: allblue_core::sanitize_device_text(name),
        detail: ClassicDetail {
            class_of_device: None,
            paired: bonded,
            rssi,
            spp_uuids: filter_spp_uuids(uuids),
            mfi_protocols: Vec::new(),
        },
    }
}

/// Thread-safe handle registry holding weak references so late JNI callbacks after close are no-ops.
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

pub(crate) fn scan_registry() -> &'static HandleRegistry<ClassicScanState> {
    static REGISTRY: OnceLock<HandleRegistry<ClassicScanState>> = OnceLock::new();
    REGISTRY.get_or_init(HandleRegistry::new)
}

pub(crate) fn session_registry() -> &'static HandleRegistry<ClassicStreamState> {
    static REGISTRY: OnceLock<HandleRegistry<ClassicStreamState>> = OnceLock::new();
    REGISTRY.get_or_init(HandleRegistry::new)
}

type Delivery = Box<dyn FnOnce() + Send>;

pub(crate) struct ClassicScanState {
    sink: Mutex<Option<Arc<dyn ScanSink>>>,
    delivery: mpsc::Sender<Delivery>,
}

impl ClassicScanState {
    pub(crate) fn new(sink: Arc<dyn ScanSink>) -> Result<Arc<Self>> {
        let (tx, rx) = mpsc::channel::<Delivery>();
        std::thread::Builder::new()
            .name("classic-android-scan".into())
            .spawn(move || {
                for task in rx {
                    task();
                }
            })
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Arc::new(Self {
            sink: Mutex::new(Some(sink)),
            delivery: tx,
        }))
    }

    pub(crate) fn on_found(&self, device: ClassicDevice) {
        if let Some(sink) = lock(&self.sink).clone() {
            let _ = self.delivery.send(Box::new(move || sink.found(device)));
        }
    }

    pub(crate) fn stop(&self) {
        lock(&self.sink).take();
    }
}

#[derive(Default)]
struct StreamInner {
    buffer: VecDeque<u8>,
    closed: bool,
    error: Option<Error>,
}

pub(crate) struct ClassicStreamState {
    inner: Mutex<StreamInner>,
    changed: Condvar,
}

impl ClassicStreamState {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(StreamInner::default()),
            changed: Condvar::new(),
        })
    }

    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.inner).closed
    }

    pub(crate) fn push_data(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut inner = lock(&self.inner);
        if inner.closed {
            return;
        }
        inner.buffer.extend(bytes);
        self.changed.notify_one();
    }

    pub(crate) fn on_disconnected(&self, error_code: i32, message: String) {
        let mut inner = lock(&self.inner);
        if inner.closed {
            return;
        }
        inner.closed = true;
        if error_code != 0 {
            let text = if message.is_empty() {
                format!("RFCOMM stream error (code {error_code})")
            } else {
                message
            };
            inner.error = Some(Error::new(decode_error_code(error_code), text));
        }
        self.changed.notify_all();
    }

    pub(crate) fn close_local(&self) {
        let mut inner = lock(&self.inner);
        inner.closed = true;
        self.changed.notify_all();
    }

    pub(crate) fn read(&self, dst: &mut [u8]) -> Result<usize> {
        if dst.is_empty() {
            return Ok(0);
        }
        let guard = lock(&self.inner);
        let mut inner = self
            .changed
            .wait_while(guard, |s| s.buffer.is_empty() && !s.closed)
            .unwrap_or_else(|e| e.into_inner());
        if !inner.buffer.is_empty() {
            let count = dst.len().min(inner.buffer.len());
            for (slot, byte) in dst.iter_mut().zip(inner.buffer.drain(..count)) {
                *slot = byte;
            }
            return Ok(count);
        }
        if let Some(err) = &inner.error {
            return Err(err.clone());
        }
        Ok(0)
    }
}
