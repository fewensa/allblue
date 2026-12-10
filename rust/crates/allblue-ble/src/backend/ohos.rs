use crate::{
    Advertisement, BleAdapterState, BleBackend, BleConnection, Characteristic, DiscoveredService,
    NotificationHandler, ScanSink, Uuid, WriteControl, WritePropertyMode,
};
use allblue_core::ohos::{self, Handle, Op, Request, Value, COMMAND_TIMEOUT, IO_POLL};
use allblue_core::{
    BleDetail, DisconnectKind, DisconnectReason, DiscoveryBackend, Error, ErrorCode, InboundSink,
    Result, WriteCancellation,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_ATT_MTU: usize = 517;

#[derive(Clone, Copy, Default)]
pub struct OhosBleBackend;

pub fn default_backend() -> OhosBleBackend {
    OhosBleBackend
}

fn uuid(value: &Value) -> Result<Uuid> {
    value
        .as_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| ohos::invalid_reply("invalid GATT UUID"))
}

fn uuids(value: &Value) -> Result<Vec<String>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    ohos::records(value)?
        .iter()
        .map(|v| uuid(v).map(|id| id.to_string()))
        .collect()
}

fn entries<K>(value: &Value, key: impl Fn(&Value) -> Result<K>) -> Result<Vec<(K, Vec<u8>)>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    ohos::records(value)?
        .iter()
        .map(|pair| {
            let bytes = ohos::records(&pair[1])?
                .iter()
                .map(|b| {
                    ohos::number(b).ok_or_else(|| ohos::invalid_reply("invalid advertisement byte"))
                })
                .collect::<Result<_>>()?;
            Ok((key(&pair[0])?, bytes))
        })
        .collect()
}

fn advertisement(value: &Value) -> Result<Advertisement> {
    Ok(Advertisement {
        id: ohos::identifier(value)?.to_owned(),
        name: ohos::device_text(&value["name"]),
        detail: BleDetail {
            address: ohos::device_text(&value["address"]),
            local_name: ohos::device_text(&value["local_name"]),
            tx_power_level: value["tx_power_level"]
                .as_i64()
                .and_then(|x| i16::try_from(x).ok()),
            service_data: entries(&value["service_data"], |v| uuid(v).map(|id| id.to_string()))?,
            rssi: value["rssi"]
                .as_i64()
                .and_then(|x| i16::try_from(x).ok())
                .unwrap_or_default(),
            connectable: value["connectable"].as_bool().unwrap_or(false),
            service_uuids: uuids(&value["service_uuids"])?,
            manufacturer_data: entries(&value["manufacturer_data"], |v| {
                ohos::number(v).ok_or_else(|| ohos::invalid_reply("invalid manufacturer ID"))
            })?,
        },
    })
}

impl BleBackend for OhosBleBackend {
    fn adapter_state(&self) -> Result<BleAdapterState> {
        Ok(
            match ohos::host()?
                .call(
                    Op::BleState,
                    Request {
                        timeout: COMMAND_TIMEOUT,
                        ..Request::default()
                    },
                )?
                .value
            {
                0 => BleAdapterState::Unknown,
                1 => BleAdapterState::Unsupported,
                2 => BleAdapterState::Unauthorized,
                3 => BleAdapterState::Off,
                4 => BleAdapterState::On,
                _ => return Err(ohos::invalid_reply("invalid BLE state")),
            },
        )
    }

    fn devices(&self) -> Result<Vec<Advertisement>> {
        let data = ohos::host()?
            .call(
                Op::BleList,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .json()?;
        ohos::records(&data)?.iter().map(advertisement).collect()
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let handle = ohos::host()?.open(
            Op::BleScan,
            Request {
                timeout: COMMAND_TIMEOUT,
                ..Request::default()
            },
        )?;
        let failed = sink.clone();
        ohos::scan(
            handle,
            move |v| {
                sink.advertisement(advertisement(&v)?);
                Ok(())
            },
            move |e| failed.report_error(e),
            || {},
        )
    }

    fn connect(&self, id: &str, timeout: Duration) -> Result<Arc<dyn BleConnection>> {
        self.connect_with_mtu(id, timeout, None)
    }

    fn connect_with_mtu(
        &self,
        id: &str,
        timeout: Duration,
        mtu: Option<u16>,
    ) -> Result<Arc<dyn BleConnection>> {
        let start = Instant::now();
        let handle = ohos::host()?.open(
            Op::BleConnect,
            Request {
                text: id,
                timeout,
                arg0: mtu.unwrap_or_default().into(),
                ..Request::default()
            },
        )?;
        let mtu = handle
            .call(
                Op::BleMtu,
                Request {
                    timeout: timeout.saturating_sub(start.elapsed()),
                    ..Request::default()
                },
            )?
            .value;
        let mtu = usize::try_from(mtu)
            .ok()
            .filter(|n| (23..=MAX_ATT_MTU).contains(n))
            .ok_or_else(|| ohos::invalid_reply("invalid ATT MTU"))?;
        Ok(Arc::new(Connection {
            handle: Arc::new(handle),
            mtu,
            notify: Arc::new(Mutex::new(HashMap::new())),
            writes: Mutex::new(()),
        }))
    }
}

struct Connection {
    handle: Arc<Handle>,
    mtu: usize,
    notify: Arc<Mutex<HashMap<Uuid, NotificationHandler>>>,
    writes: Mutex<()>,
}

impl Connection {
    fn write_packet(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        bytes: &[u8],
        prepare: impl FnOnce() -> Result<Duration>,
    ) -> Result<usize> {
        let _write = self.writes.lock().unwrap_or_else(|e| e.into_inner());
        let timeout = prepare()?;
        self.handle
            .call(
                Op::BleWrite,
                Request {
                    uuid: characteristic.0.to_be_bytes(),
                    text: &service.to_string(),
                    timeout,
                    flags: u32::from(property == WritePropertyMode::WithResponse),
                    data: bytes,
                    ..Request::default()
                },
            )
            .map_err(|error| {
                let error = Error::from(error);
                if error.code() == ErrorCode::Timeout {
                    error.with_delivery_unknown()
                } else {
                    error
                }
            })?
            .count(bytes.len())
            .map_err(Into::into)
    }
}

fn service(v: &Value) -> Result<DiscoveredService> {
    let characteristics = ohos::records(&v["characteristics"])?
        .iter()
        .map(|v| {
            let mut properties = 0;
            for (key, bit) in [
                ("read", Characteristic::READ),
                ("write", Characteristic::WRITE),
                (
                    "write_without_response",
                    Characteristic::WRITE_WITHOUT_RESPONSE,
                ),
                ("notify", Characteristic::NOTIFY),
                ("indicate", Characteristic::INDICATE),
            ] {
                if v[key].as_bool() == Some(true) {
                    properties |= bit;
                }
            }
            Ok(Characteristic {
                uuid: uuid(&v["uuid"])?,
                properties,
            })
        })
        .collect::<Result<_>>()?;
    Ok(DiscoveredService {
        uuid: uuid(&v["uuid"])?,
        characteristics,
    })
}

impl BleConnection for Connection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        let data = self
            .handle
            .call(
                Op::BleServices,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .json()?;
        ohos::records(&data)?.iter().map(service).collect()
    }

    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let handle = self.handle.clone();
        let notify = self.notify.clone();
        allblue_core::spawn_worker(
            Some("ohos-ble-notify"),
            Box::new(move || {
                while handle.is_live() {
                    match handle.call(
                        Op::BleNotifyNext,
                        Request {
                            timeout: IO_POLL,
                            read_limit: MAX_ATT_MTU,
                            ..Request::default()
                        },
                    ) {
                        Ok(reply) => {
                            let Some(uuid) = reply.uuid else {
                                sink.report_error(ohos::invalid_reply("missing notification UUID"));
                                continue;
                            };
                            let callback = notify
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .get(&Uuid(u128::from_be_bytes(uuid)))
                                .cloned();
                            if handle.is_live() {
                                if let Some(callback) = callback {
                                    callback(&reply.data);
                                }
                            }
                        }
                        Err(e) if e.code() == ErrorCode::Timeout => {}
                        Err(e) => {
                            if handle.is_live() {
                                let kind = if e.code() == ErrorCode::Disconnected {
                                    DisconnectKind::BluetoothLinkLost
                                } else {
                                    DisconnectKind::TransportError
                                };
                                sink.disconnect(DisconnectReason::new(kind).with_error(e.into()));
                            }
                            let _ = handle.close();
                            break;
                        }
                    }
                }
            }),
        )
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(())
    }

    fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        handler: NotificationHandler,
    ) -> Result<()> {
        self.notify
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(characteristic, handler);
        let result = self.handle.call(
            Op::BleSubscribe,
            Request {
                uuid: characteristic.0.to_be_bytes(),
                text: &service.to_string(),
                timeout: COMMAND_TIMEOUT,
                ..Request::default()
            },
        );
        if result.is_err() {
            self.notify
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&characteristic);
        }
        result.map(drop).map_err(Into::into)
    }

    fn negotiated_mtu(&self) -> usize {
        self.mtu
    }

    fn read_characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        Ok(self
            .handle
            .call(
                Op::BleRead,
                Request {
                    uuid: characteristic.0.to_be_bytes(),
                    text: &service.to_string(),
                    timeout,
                    read_limit: 512,
                    ..Request::default()
                },
            )?
            .data)
    }

    fn read_rssi(&self) -> Result<i16> {
        let value = self
            .handle
            .call(
                Op::BleRssi,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .value;
        i16::try_from(value).map_err(|_| ohos::invalid_reply("invalid RSSI"))
    }

    fn is_write_ready(&self) -> bool {
        self.handle.is_live()
    }

    fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        bytes: &[u8],
    ) -> Result<usize> {
        self.write_packet(service, characteristic, property, bytes, || {
            Ok(COMMAND_TIMEOUT)
        })
    }

    fn write_tracked(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        bytes: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        let written = self.write_packet(service, characteristic, property, bytes, || {
            cancel.check()?;
            Ok(COMMAND_TIMEOUT)
        })?;
        if written == bytes.len() {
            submitted();
        }
        Ok(written)
    }

    fn controlled_write_mtu(&self) -> Option<usize> {
        Some(self.mtu.saturating_sub(3))
    }

    fn write_with_control(
        &self,
        service: Uuid,
        characteristic: Uuid,
        property: WritePropertyMode,
        bytes: &[u8],
        control: &WriteControl,
    ) -> Result<usize> {
        self.write_packet(service, characteristic, property, bytes, || {
            control.check()?;
            Ok(control.deadline().saturating_duration_since(Instant::now()))
        })
    }

    fn close(&self) -> Result<()> {
        self.handle.close().map_err(Into::into)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.handle.close();
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
