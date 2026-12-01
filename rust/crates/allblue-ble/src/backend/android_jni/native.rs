use super::state::{
    build_advertisement, decode_connected_devices, decode_services, parse_bridge_error,
    scan_registry, session_registry,
};
use crate::{Advertisement, Uuid};
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::jni_ext::JavaVmSlot;
use jni::{
    objects::{JByteArray, JClass, JIntArray, JObject, JObjectArray, JString, JValue},
    sys::{jboolean, jint, jlong},
    JNIEnv, JavaVM,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

const BRIDGE_CLASS: &str = "io/allblue/android/ALLBlueBleBridge";

static JAVA_VM: JavaVmSlot = JavaVmSlot::new();

pub fn register_java_vm(vm: JavaVM) -> Result<()> {
    JAVA_VM
        .install(vm)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

fn maybe_install_vm(env: &JNIEnv<'_>) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = JAVA_VM.install(vm);
    }
}

fn jni_err(context: &str, err: jni::errors::Error) -> Error {
    Error::new(ErrorCode::Io, format!("{context}: {err}"))
}

fn check_jni_exception(env: &mut JNIEnv<'_>, context: &str) -> Result<()> {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err(Error::new(
            ErrorCode::Io,
            format!("{context}: Java exception raised"),
        ));
    }
    Ok(())
}

fn read_jstring(env: &mut JNIEnv<'_>, value: &JString<'_>) -> String {
    if value.is_null() {
        return String::new();
    }
    env.get_string(value)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_string_array(env: &mut JNIEnv<'_>, array: &JObjectArray<'_>) -> Result<Vec<String>> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    let len = env
        .get_array_length(array)
        .map_err(|e| jni_err("get_array_length", e))?;
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    for i in 0..len {
        let obj = env
            .get_object_array_element(array, i)
            .map_err(|e| jni_err("get_object_array_element", e))?;
        if obj.is_null() {
            out.push(String::new());
        } else {
            let jstr = JString::from(obj);
            out.push(read_jstring(env, &jstr));
        }
    }
    Ok(out)
}

fn read_int_array(env: &mut JNIEnv<'_>, array: &JIntArray<'_>) -> Result<Vec<i32>> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    let len = env
        .get_array_length(array)
        .map_err(|e| jni_err("get_int_array_length", e))?;
    let count = usize::try_from(len).unwrap_or(0);
    let mut out = vec![0i32; count];
    if count > 0 {
        env.get_int_array_region(array, 0, &mut out)
            .map_err(|e| jni_err("get_int_array_region", e))?;
    }
    Ok(out)
}

fn check_optional_error_string(env: &mut JNIEnv<'_>, obj: JObject<'_>) -> Result<()> {
    if obj.is_null() {
        return Ok(());
    }
    let text = read_jstring(env, &JString::from(obj));
    if text.is_empty() {
        Ok(())
    } else {
        Err(parse_bridge_error(&text))
    }
}

pub(crate) fn get_connected_devices() -> Result<Vec<Advertisement>> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let raw = env
        .call_static_method(class, "getConnectedDevices", "()[Ljava/lang/String;", &[])
        .map_err(|e| jni_err("ALLBlueBleBridge.getConnectedDevices", e))?;
    check_jni_exception(&mut env, "getConnectedDevices")?;
    let obj = raw
        .l()
        .map_err(|e| jni_err("unwrap getConnectedDevices", e))?;
    let entries = read_string_array(&mut env, &JObjectArray::from(obj))?;
    decode_connected_devices(&entries)
}

pub(crate) fn start_scan(handle: u64) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let raw = env
        .call_static_method(
            class,
            "startScan",
            "(J)Ljava/lang/String;",
            &[JValue::Long(handle as jlong)],
        )
        .map_err(|e| jni_err("ALLBlueBleBridge.startScan", e))?;
    check_jni_exception(&mut env, "startScan")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap startScan", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn stop_scan(handle: u64) {
    let Ok(mut env) = JAVA_VM.attach() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        return;
    };
    let _ = env.call_static_method(class, "stopScan", "(J)V", &[JValue::Long(handle as jlong)]);
    let _ = env.exception_clear();
}

pub(crate) fn connect(handle: u64, address: &str) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let jaddr = env
        .new_string(address)
        .map_err(|e| jni_err("new_string address", e))?;
    let raw = env
        .call_static_method(
            class,
            "connect",
            "(JLjava/lang/String;)Ljava/lang/String;",
            &[JValue::Long(handle as jlong), JValue::Object(&jaddr)],
        )
        .map_err(|e| jni_err("ALLBlueBleBridge.connect", e))?;
    check_jni_exception(&mut env, "connect")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap connect", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn enable_notifications(handle: u64, service: Uuid, characteristic: Uuid) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let jsvc = env
        .new_string(service.to_string())
        .map_err(|e| jni_err("new_string service", e))?;
    let jchr = env
        .new_string(characteristic.to_string())
        .map_err(|e| jni_err("new_string characteristic", e))?;
    let raw = env
        .call_static_method(
            class,
            "enableNotifications",
            "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Long(handle as jlong),
                JValue::Object(&jsvc),
                JValue::Object(&jchr),
            ],
        )
        .map_err(|e| jni_err("ALLBlueBleBridge.enableNotifications", e))?;
    check_jni_exception(&mut env, "enableNotifications")?;
    let obj = raw
        .l()
        .map_err(|e| jni_err("unwrap enableNotifications", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn write_characteristic(
    handle: u64,
    service: Uuid,
    characteristic: Uuid,
    with_response: bool,
    packet: &[u8],
) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let jsvc = env
        .new_string(service.to_string())
        .map_err(|e| jni_err("new_string service", e))?;
    let jchr = env
        .new_string(characteristic.to_string())
        .map_err(|e| jni_err("new_string characteristic", e))?;
    let jdata = env
        .byte_array_from_slice(packet)
        .map_err(|e| jni_err("byte_array_from_slice", e))?;
    let raw = env
        .call_static_method(
            class,
            "writeCharacteristic",
            "(JLjava/lang/String;Ljava/lang/String;Z[B)Ljava/lang/String;",
            &[
                JValue::Long(handle as jlong),
                JValue::Object(&jsvc),
                JValue::Object(&jchr),
                JValue::Bool(u8::from(with_response)),
                JValue::Object(&jdata),
            ],
        )
        .map_err(|e| jni_err("ALLBlueBleBridge.writeCharacteristic", e))?;
    check_jni_exception(&mut env, "writeCharacteristic")?;
    let obj = raw
        .l()
        .map_err(|e| jni_err("unwrap writeCharacteristic", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn read_rssi(handle: u64) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueBleBridge", e))?;
    let raw = env
        .call_static_method(
            class,
            "readRssi",
            "(J)Ljava/lang/String;",
            &[JValue::Long(handle as jlong)],
        )
        .map_err(|e| jni_err("ALLBlueBleBridge.readRssi", e))?;
    check_jni_exception(&mut env, "readRssi")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap readRssi", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn close_connection(handle: u64) {
    let Ok(mut env) = JAVA_VM.attach() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        return;
    };
    let _ = env.call_static_method(
        class,
        "closeConnection",
        "(J)V",
        &[JValue::Long(handle as jlong)],
    );
    let _ = env.exception_clear();
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeInit<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| maybe_install_vm(&env)));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanResult<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    scan_handle: jlong,
    address: JString<'local>,
    name: JString<'local>,
    rssi: jint,
    connectable: jboolean,
    service_uuids: JObjectArray<'local>,
    manufacturer_ids: JIntArray<'local>,
    manufacturer_data: JObjectArray<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        let Some(state) = scan_registry().get(scan_handle as u64) else {
            return;
        };
        let addr = read_jstring(&mut env, &address);
        if addr.is_empty() {
            return;
        }
        let dev_name = read_jstring(&mut env, &name);
        let uuids = read_string_array(&mut env, &service_uuids).unwrap_or_default();
        let mfg_ids = read_int_array(&mut env, &manufacturer_ids).unwrap_or_default();
        let mut mfg = Vec::with_capacity(mfg_ids.len());
        if !manufacturer_data.is_null() {
            for (idx, company) in mfg_ids.into_iter().enumerate() {
                if let Ok(elem) = env.get_object_array_element(&manufacturer_data, idx as i32) {
                    if !elem.is_null() {
                        if let Ok(bytes) = env.convert_byte_array(JByteArray::from(elem)) {
                            mfg.push(((company & 0xffff) as u16, bytes));
                        }
                    }
                }
            }
        }
        let clamped_rssi = rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let ad = build_advertisement(addr, dev_name, clamped_rssi, connectable != 0, uuids, mfg);
        state.on_result(ad);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleScanFailed<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    scan_handle: jlong,
    error_code: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = scan_registry().get(scan_handle as u64) {
            state.on_failed(error_code);
        }
    }));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleConnected<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    mtu: jint,
    service_uuids: JObjectArray<'local>,
    service_char_counts: JIntArray<'local>,
    char_uuids: JObjectArray<'local>,
    char_properties: JIntArray<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        let svcs = read_string_array(&mut env, &service_uuids).unwrap_or_default();
        let counts = read_int_array(&mut env, &service_char_counts).unwrap_or_default();
        let chars = read_string_array(&mut env, &char_uuids).unwrap_or_default();
        let props = read_int_array(&mut env, &char_properties).unwrap_or_default();
        let services = decode_services(&svcs, &counts, &chars, &props);
        state.on_connected(usize::try_from(mtu).unwrap_or(23), services);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleConnectFailed<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    error_code: jint,
    message: JString<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let msg = read_jstring(&mut env, &message);
            state.on_connect_failed(error_code, msg);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleDisconnected<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_disconnected(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleMtuChanged<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    mtu: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_mtu_changed(usize::try_from(mtu).unwrap_or(23));
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleSubscribeComplete<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    _service_uuid: JString<'local>,
    _char_uuid: JString<'local>,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_subscribe_complete(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleNotification<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    service_uuid: JString<'local>,
    char_uuid: JString<'local>,
    value: JByteArray<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        let Ok(svc) = read_jstring(&mut env, &service_uuid).parse::<Uuid>() else {
            return;
        };
        let Ok(chr) = read_jstring(&mut env, &char_uuid).parse::<Uuid>() else {
            return;
        };
        let bytes = if value.is_null() {
            Vec::new()
        } else {
            env.convert_byte_array(value).unwrap_or_default()
        };
        state.on_notification(svc, chr, bytes);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleWriteComplete<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_write_complete(status);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleWriteReady<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            state.on_write_ready();
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueBleBridge_nativeOnBleRssiRead<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    rssi: jint,
    status: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let clamped = rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            state.on_rssi_read(clamped, status);
        }
    }));
}
