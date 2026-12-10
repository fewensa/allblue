//! Shared Android USB Host adapter. Register from JNI_OnLoad on the application
//! class loader before calling discovery or opening a discovered attachment.
use super::android_fd::Device;
use crate::{discovery::device, UsbConnection, UsbDetail, UsbEndpoint, UsbTransportBackend};
use allblue_core::{
    ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
};
use allblue_pal::jni_ext::{sys, Env, JavaVmSlot, Reply, Return};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

static HOST: JavaVmSlot = JavaVmSlot::new();
static SCANS: Mutex<Vec<(u64, mpsc::SyncSender<()>)>> = Mutex::new(Vec::new());

fn io(e: impl ToString) -> Error {
    Error::new(ErrorCode::Io, e.to_string())
}

fn decode(row: &[String]) -> Result<ALLBlueDevice> {
    let [id, vid, pid, name, serial, path, descriptors] = row else {
        return Err(io("Invalid USB device record"));
    };
    let interfaces = descriptors
        .split(';')
        .filter(|s| !s.is_empty())
        .map(parse_interface)
        .collect::<Result<_>>()?;
    Ok(device(
        id.clone(),
        Some(name.clone()),
        UsbDetail {
            vid: vid.parse().map_err(io)?,
            pid: pid.parse().map_err(io)?,
            serial_number: (!serial.is_empty()).then(|| serial.clone()),
            interface_number: None,
            device_name: Some(path.clone()),
            interfaces,
        },
    ))
}

fn parse_interface(descriptor: &str) -> Result<crate::UsbInterfaceDescriptor> {
    let fields = descriptor
        .split(',')
        .map(str::parse)
        .collect::<std::result::Result<Vec<u8>, _>>()
        .map_err(io)?;
    let [number, alternate_setting, class_code, subclass_code, protocol_code, endpoint_count] =
        fields[..]
    else {
        return Err(io("Invalid USB interface descriptor"));
    };
    Ok(crate::UsbInterfaceDescriptor {
        number,
        alternate_setting,
        class_code,
        subclass_code,
        protocol_code,
        endpoint_count,
    })
}

extern "system" fn changed(
    raw: *mut sys::JNIEnv,
    _: sys::jclass,
    kind: sys::jint,
    row: sys::jobjectArray,
) {
    use crate::{UsbHotplugEvent, UsbHotplugKind::*};
    let event = (|| {
        let kind = match kind {
            1 => Attached,
            2 => PermissionGranted,
            3 => Detached,
            _ => return Err(io("Invalid Android USB event")),
        };
        // SAFETY: this registered static method receives the current thread environment
        // and a live String[] for the duration of this call.
        let row = unsafe { Env::from_raw(raw).strings(row) }.map_err(io)?;
        Ok(UsbHotplugEvent {
            kind,
            device: crate::discovery::display_device(decode(&row)?),
        })
    })();
    crate::hotplug::publish(event);
    for (_, tx) in SCANS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = tx.try_send(());
    }
}

extern "system" fn grant_status(_: *mut sys::JNIEnv, _: sys::jclass) -> sys::jint {
    super::android_grant_control::status()
}

pub fn register(env: &Env) -> Result<()> {
    let class = c"io/allblue/android/ALLBlueUsbBridge";
    // SAFETY: signatures below match the static native declarations on ALLBlueUsbBridge.
    unsafe {
        env.register(
            class,
            &[
                sys::JNINativeMethod {
                    name: c"devicesChanged".as_ptr().cast_mut(),
                    signature: c"(I[Ljava/lang/String;)V".as_ptr().cast_mut(),
                    fnPtr: changed as *mut std::ffi::c_void,
                },
                sys::JNINativeMethod {
                    name: c"grantStatus".as_ptr().cast_mut(),
                    signature: c"()I".as_ptr().cast_mut(),
                    fnPtr: grant_status as *mut std::ffi::c_void,
                },
            ],
        )
    }
    .map_err(io)?;
    HOST.install(
        env,
        class,
        &[
            (c"snapshot", c"()[Ljava/lang/String;"),
            (c"accessFromNative", c"(Ljava/lang/String;ZJZ)I"),
            (c"openSelected", c"(Ljava/lang/String;)I"),
            (c"closeConnection", c"(I)V"),
            (c"enableNativeEvents", c"()V"),
        ],
    )
    .map_err(io)?;
    let env = HOST.attach().map_err(io)?;
    // SAFETY: method 4 is enableNativeEvents()V.
    unsafe { env.invoke(4, &[], Return::Void) }.map_err(io)?;
    Ok(())
}

fn checked(n: i32) -> Result<i32> {
    let code = match n {
        0.. => return Ok(n),
        -1 => ErrorCode::InvalidArg,
        -2 => ErrorCode::NotFound,
        -3 => ErrorCode::Permission,
        -4 => ErrorCode::Timeout,
        -5 => ErrorCode::Disconnected,
        -7 => ErrorCode::Unsupported,
        -11 => ErrorCode::Cancelled,
        _ => ErrorCode::Io,
    };
    Err(Error::new(code, "Android USB host operation failed"))
}

fn id(endpoint: &UsbEndpoint) -> Result<&str> {
    endpoint
        .device_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidArg,
                "Select a discovered Android USB attachment",
            )
        })
}

/// Check a grant silently, or request it for this attachment on a worker thread.
pub fn access(endpoint: &UsbEndpoint, interactive: bool, timeout: Duration) -> Result<()> {
    grant(endpoint, interactive, timeout, false)
}

/// Prepare an exact USB attachment within an existing open cancellation/deadline scope.
pub fn access_with_control(
    endpoint: &UsbEndpoint,
    interactive: bool,
    timeout: Duration,
    control: &allblue_core::OpenControl,
) -> Result<()> {
    super::android_grant_control::with_control(control, || {
        grant(endpoint, interactive, timeout, true)
    })
}

fn grant(
    endpoint: &UsbEndpoint,
    interactive: bool,
    timeout: Duration,
    controlled: bool,
) -> Result<()> {
    let env = HOST.attach().map_err(io)?;
    let args = [
        env.string_arg(id(endpoint)?).map_err(io)?,
        sys::jvalue { z: interactive },
        sys::jvalue {
            j: i64::try_from(timeout.as_millis()).unwrap_or(i64::MAX),
        },
        sys::jvalue { z: controlled },
    ];
    // SAFETY: method 1 takes String, boolean, long, boolean and returns int.
    match unsafe { env.invoke(1, &args, Return::Int) }.map_err(io)? {
        Reply::Int(n) => checked(n).map(|_| ()),
        _ => Err(io("Invalid USB access reply")),
    }
}

struct Scan(u64);
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        SCANS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(n, _)| *n != self.0);
    }
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Claim the selected interface using an owned Android descriptor. The source
/// UsbDeviceConnection remains live until open has duplicated its descriptor.
pub fn open_device(
    endpoint: &UsbEndpoint,
    accept: impl Fn(u16, u16, &crate::backend::UsbInterface) -> bool,
) -> Result<Device> {
    let env = HOST.attach().map_err(io)?;
    let name = env.string_arg(id(endpoint)?).map_err(io)?;
    // SAFETY: method 2 takes String and returns a borrowed descriptor or error.
    let Reply::Int(n) = (unsafe { env.invoke(2, &[name], Return::Int) }).map_err(io)? else {
        return Err(io("Invalid USB open reply"));
    };
    let fd = checked(n)?;
    let file = super::android_fd::duplicate_descriptor(fd);
    // SAFETY: method 3 takes the FD retained by openSelected and returns void.
    unsafe { env.invoke(3, &[sys::jvalue { i: fd }], Return::Void) }.map_err(io)?;
    Device::open_file(file?, endpoint, &accept)
}

pub struct AndroidUsbBackend;
impl UsbTransportBackend for AndroidUsbBackend {
    fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
        let env = HOST.attach().map_err(io)?;
        // SAFETY: method 0 has no arguments and returns a string array.
        let Reply::Strings(rows) = (unsafe { env.invoke(0, &[], Return::Strings) }).map_err(io)?
        else {
            return Err(io("Invalid USB snapshot"));
        };
        let (status, data) = rows.split_first().ok_or_else(|| io("Missing USB status"))?;
        checked(status.parse().map_err(io)?)?;
        let rows = data.chunks_exact(7);
        if !rows.remainder().is_empty() {
            return Err(io("Truncated USB snapshot"));
        }
        rows.map(decode).collect()
    }

    fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        SCANS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, tx));
        let scan = Scan(id);
        let errors = sink.clone();
        let refresh = move |known: &mut HashMap<String, ALLBlueDevice>| -> Result<()> {
            let mut next = HashMap::new();
            for device in AndroidUsbBackend.devices()? {
                if known.get(&device.id) != Some(&device) {
                    sink.push_device(device.clone());
                }
                next.insert(device.id.clone(), device);
            }
            *known = next;
            Ok(())
        };
        let mut known = HashMap::new();
        refresh(&mut known)?;
        allblue_core::spawn_worker(
            Some("usb-attachments"),
            Box::new(move || {
                while rx.recv().is_ok() {
                    if let Err(error) = refresh(&mut known) {
                        errors.report_error(error);
                        break;
                    }
                }
            }),
        )
        .map_err(io)?;
        Ok(Box::new(scan))
    }

    fn connect(
        &self,
        endpoint: &UsbEndpoint,
        sink: Arc<dyn InboundSink>,
    ) -> Result<Arc<dyn UsbConnection>> {
        let device = open_device(endpoint, |_, _, _| true)?;
        let (stream, _) = device.start(sink.clone(), move |data| sink.push_data(data))?;
        Ok(stream)
    }
}
