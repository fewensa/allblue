use super::state::{
    build_advertisement, decode_connected_devices, decode_services, parse_bridge_error,
    scan_registry, session_registry,
};
use crate::{Advertisement, Uuid};
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::{
    jni_ext::{sys::*, Descriptor, Env, JavaVmSlot, Reply, Return},
    PalError,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

static JAVA_VM: JavaVmSlot = JavaVmSlot::new();
static ADAPTER_VM: JavaVmSlot = JavaVmSlot::new();

#[repr(usize)]
enum Method {
    GetConnectedDevices,
    StartScan,
    StopScan,
    Connect,
    ReadCharacteristic,
    EnableNotifications,
    WriteCharacteristic,
    ReadRssi,
    CloseConnection,
}

const METHODS: &[Descriptor] = &[
    (c"getConnectedDevices", c"()[Ljava/lang/String;"),
    (c"startScan", c"(J)Ljava/lang/String;"),
    (c"stopScan", c"(J)V"),
    (c"connect", c"(JLjava/lang/String;I)Ljava/lang/String;"),
    (
        c"readCharacteristic",
        c"(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    ),
    (
        c"enableNotifications",
        c"(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    ),
    (
        c"writeCharacteristic",
        c"(JLjava/lang/String;Ljava/lang/String;Z[B)Ljava/lang/String;",
    ),
    (c"readRssi", c"(J)Ljava/lang/String;"),
    (c"closeConnection", c"(J)V"),
];

pub fn register_java_vm(env: &Env) -> Result<()> {
    super::tracked_write::register(env);
    // A previous Android bridge can still perform I/O without exposing passive state.
    let _ = ADAPTER_VM.install(
        env,
        c"io/allblue/android/ALLBlueBleBridge",
        &[(c"adapterState", c"()I")],
    );
    JAVA_VM
        .install(env, c"io/allblue/android/ALLBlueBleBridge", METHODS)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

pub(crate) fn adapter_state() -> Result<crate::BleAdapterState> {
    use crate::BleAdapterState::*;
    let Ok(env) = ADAPTER_VM.attach() else {
        return Ok(Unknown);
    };
    // SAFETY: the single cached descriptor is adapterState()I.
    let value = unsafe { env.invoke(0, &[], Return::Int) }.map_err(io)?;
    Ok(match value {
        Reply::Int(1) => On,
        Reply::Int(2) => Off,
        Reply::Int(3) => Unauthorized,
        Reply::Int(4) => Unsupported,
        _ => Unknown,
    })
}

fn io(error: PalError) -> Error {
    Error::new(ErrorCode::Io, error.context)
}

fn bridge_status(reply: Reply) -> Result<()> {
    match reply {
        Reply::String(text) if text.is_empty() => Ok(()),
        Reply::String(text) => Err(parse_bridge_error(&text)),
        _ => Err(Error::new(ErrorCode::Internal, "Invalid bridge result")),
    }
}

pub(crate) fn get_connected_devices() -> Result<Vec<Advertisement>> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [];
    // SAFETY: getConnectedDevices is registered with descriptor ()[Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::GetConnectedDevices as usize, &args, Return::Strings) }
        .map_err(io)?;
    let Reply::Strings(entries) = reply else {
        return Err(Error::new(ErrorCode::Internal, "Invalid bridge result"));
    };
    decode_connected_devices(&entries)
}

pub(crate) fn start_scan(handle: u64) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: startScan is registered with descriptor (J)Ljava/lang/String;.
    let reply =
        unsafe { env.invoke(Method::StartScan as usize, &args, Return::String) }.map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn stop_scan(handle: u64) {
    let Ok(env) = JAVA_VM.attach() else { return };
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: stopScan is registered with descriptor (J)V.
    let _ = unsafe { env.invoke(Method::StopScan as usize, &args, Return::Void) };
}

pub(crate) fn connect(handle: u64, address: &str, mtu: u16) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.string_arg(address).map_err(io)?,
        jvalue { i: i32::from(mtu) },
    ];
    // SAFETY: connect is registered with descriptor (JLjava/lang/String;I)Ljava/lang/String;.
    let reply =
        unsafe { env.invoke(Method::Connect as usize, &args, Return::String) }.map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn read_characteristic(handle: u64, service: Uuid, characteristic: Uuid) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.string_arg(&service.to_string()).map_err(io)?,
        env.string_arg(&characteristic.to_string()).map_err(io)?,
    ];
    // SAFETY: readCharacteristic is registered with descriptor (JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::ReadCharacteristic as usize, &args, Return::String) }
        .map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn enable_notifications(handle: u64, service: Uuid, characteristic: Uuid) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.string_arg(&service.to_string()).map_err(io)?,
        env.string_arg(&characteristic.to_string()).map_err(io)?,
    ];
    // SAFETY: enableNotifications is registered with descriptor (JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::EnableNotifications as usize, &args, Return::String) }
        .map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn write_characteristic(
    handle: u64,
    service: Uuid,
    characteristic: Uuid,
    with_response: bool,
    packet: &[u8],
) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.string_arg(&service.to_string()).map_err(io)?,
        env.string_arg(&characteristic.to_string()).map_err(io)?,
        jvalue { z: with_response },
        env.bytes_arg(packet).map_err(io)?,
    ];
    // SAFETY: writeCharacteristic is registered with descriptor (JLjava/lang/String;Ljava/lang/String;Z[B)Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::WriteCharacteristic as usize, &args, Return::String) }
        .map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn read_rssi(handle: u64) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: readRssi is registered with descriptor (J)Ljava/lang/String;.
    let reply =
        unsafe { env.invoke(Method::ReadRssi as usize, &args, Return::String) }.map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn close_connection(handle: u64) {
    let Ok(env) = JAVA_VM.attach() else { return };
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: closeConnection is registered with descriptor (J)V.
    let _ = unsafe { env.invoke(Method::CloseConnection as usize, &args, Return::Void) };
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeInit(
    env: Env,
    _class: jclass,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| register_java_vm(&env)));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanResult(
    env: Env,
    _class: jclass,
    scan_handle: jlong,
    address: jstring,
    name: jstring,
    rssi: jint,
    connectable: jboolean,
    service_uuids: jobjectArray,
    manufacturer_ids: jintArray,
    manufacturer_data: jobjectArray,
) {
    // SAFETY: The legacy callback supplies the same base fields and no additional metadata.
    unsafe {
        Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanResultV2(
            env,
            _class,
            scan_handle,
            address,
            name,
            rssi,
            connectable,
            service_uuids,
            manufacturer_ids,
            manufacturer_data,
            std::ptr::null_mut(),
            i32::MIN,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanResultV2(
    env: Env,
    _class: jclass,
    scan_handle: jlong,
    address: jstring,
    name: jstring,
    rssi: jint,
    connectable: jboolean,
    service_uuids: jobjectArray,
    manufacturer_ids: jintArray,
    manufacturer_data: jobjectArray,
    local_name: jstring,
    tx_power_dbm: jint,
    service_data_uuids: jobjectArray,
    service_data: jobjectArray,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let Some(state) = scan_registry().get(scan_handle as u64) else {
            return;
        };
        let addr = env.string(address).unwrap_or_default();
        if addr.is_empty() {
            return;
        }
        let dev_name = env.string(name).unwrap_or_default();
        let uuids = env.strings(service_uuids).unwrap_or_default();
        let mfg_ids = env.ints(manufacturer_ids).unwrap_or_default();
        let packets = env.packets(manufacturer_data).unwrap_or_default();
        let mfg = mfg_ids
            .into_iter()
            .zip(packets)
            .filter_map(|(id, bytes)| Some((id as u16, bytes?)))
            .collect();
        let clamped_rssi = rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let mut ad = build_advertisement(addr, dev_name, clamped_rssi, connectable, uuids, mfg);
        if !local_name.is_null() {
            ad.detail.local_name = env
                .string(local_name)
                .ok()
                .and_then(allblue_core::sanitize_device_text);
        }
        ad.detail.tx_power_level = i16::try_from(tx_power_dbm).ok();
        if !service_data_uuids.is_null() && !service_data.is_null() {
            ad.detail.service_data = env
                .strings(service_data_uuids)
                .unwrap_or_default()
                .into_iter()
                .zip(env.packets(service_data).unwrap_or_default())
                .filter_map(|(uuid, data)| Some((uuid, data?)))
                .collect();
        }
        state.on_result(ad);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanFailed(
    _env: Env,
    _class: jclass,
    scan_handle: jlong,
    error_code: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = scan_registry().get(scan_handle as u64) {
            state.on_failed(error_code);
        }
    }));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleConnected(
    env: Env,
    _class: jclass,
    conn_handle: jlong,
    mtu: jint,
    service_uuids: jobjectArray,
    service_char_counts: jintArray,
    char_uuids: jobjectArray,
    char_properties: jintArray,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        let svcs = env.strings(service_uuids).unwrap_or_default();
        let counts = env.ints(service_char_counts).unwrap_or_default();
        let chars = env.strings(char_uuids).unwrap_or_default();
        let props = env.ints(char_properties).unwrap_or_default();
        let services = decode_services(&svcs, &counts, &chars, &props);
        state.on_connected(usize::try_from(mtu).unwrap_or(23), services);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleConnectFailed(
    env: Env,
    _class: jclass,
    conn_handle: jlong,
    error_code: jint,
    message: jstring,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let msg = env.string(message).unwrap_or_default();
            state.on_connect_failed(error_code, msg);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleDisconnected(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_disconnected(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleMtuChanged(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
    mtu: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_mtu_changed(usize::try_from(mtu).unwrap_or(23));
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleSubscribeComplete(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
    _service_uuid: jstring,
    _char_uuid: jstring,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_subscribe_complete(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleNotification(
    env: Env,
    _class: jclass,
    conn_handle: jlong,
    service_uuid: jstring,
    char_uuid: jstring,
    value: jbyteArray,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        let Ok(svc) = env.string(service_uuid).unwrap_or_default().parse::<Uuid>() else {
            return;
        };
        let Ok(chr) = env.string(char_uuid).unwrap_or_default().parse::<Uuid>() else {
            return;
        };
        let bytes = if value.is_null() {
            Vec::new()
        } else {
            env.bytes(value, i32::MAX).unwrap_or_default()
        };
        state.on_notification(svc, chr, bytes);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleWriteComplete(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_write_complete(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleWriteReady(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_write_ready();
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleRssiRead(
    _env: Env,
    _class: jclass,
    conn_handle: jlong,
    rssi: jint,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let clamped = rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            state.on_rssi_read(clamped, status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleRead(
    env: Env,
    _class: jclass,
    handle: jlong,
    value: jbyteArray,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(state) = session_registry().get(handle as u64) {
            if let Some(reader) = super::state::lock(&state.pending).read.take() {
                let result = if status == 0 {
                    // SAFETY: the Java callback lends a byte array for the duration of this call.
                    unsafe { env.bytes(value, i32::MAX) }.map_err(io)
                } else {
                    Err(Error::new(ErrorCode::Io, "GATT read failed").with_os_error(status))
                };
                let _ = reader.send(result);
            }
        }
    }));
}
