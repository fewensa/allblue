/// A physical serial is useful for opening a device; a generated location is not.
pub(super) fn parse_usb_hardware_id(id: &str) -> Option<(u16, u16, Option<u8>, Option<String>)> {
    let mut parts = id.split('\\');
    let (bus, hardware, tail) = (parts.next()?, parts.next()?, parts.next()?);
    if !bus.eq_ignore_ascii_case("USB") || parts.next().is_some() || tail.is_empty() {
        return None;
    }
    let mut vid = None;
    let mut pid = None;
    let mut interface = None;
    for field in hardware.to_ascii_uppercase().split('&') {
        if let Some(value) = field.strip_prefix("VID_") {
            vid = Some(hex(value, 4)?);
        } else if let Some(value) = field.strip_prefix("PID_") {
            pid = Some(hex(value, 4)?);
        } else if let Some(value) = field.strip_prefix("MI_") {
            interface = Some(hex(value, 2)? as u8);
        }
    }
    Some((
        vid?,
        pid?,
        interface,
        (!tail.contains('&')).then(|| tail.to_owned()),
    ))
}

/// Keep the interface identity while matching the USB device seen by native enumeration.
fn resolve_identity(
    id: &str,
    parent: impl FnOnce() -> Option<String>,
) -> Option<(String, crate::UsbDetail)> {
    let (vid, pid, interface_number, mut serial_number) = parse_usb_hardware_id(id)?;
    let mut physical_id = id.to_ascii_uppercase();
    if let Some(parent) = interface_number.and_then(|_| parent()) {
        if let Some((v, p, None, serial)) = parse_usb_hardware_id(&parent) {
            if (v, p) == (vid, pid) {
                physical_id = parent.to_ascii_uppercase();
                serial_number = serial_number.or(serial);
            }
        }
    }
    Some((
        physical_id,
        crate::UsbDetail {
            vid,
            pid,
            interface_number,
            serial_number,
            ..Default::default()
        },
    ))
}

fn hex(field: &str, width: usize) -> Option<u16> {
    (field.len() == width && field.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| u16::from_str_radix(field, 16).ok())
        .flatten()
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Ieee1284Id {
    pub(super) manufacturer: Option<String>,
    pub(super) model: Option<String>,
    pub(super) serial: Option<String>,
}

pub(super) fn parse_ieee1284_device_id(raw: &[u8]) -> Ieee1284Id {
    let mut id = Ieee1284Id::default();
    let Some(&[hi, lo]) = raw.get(..2) else {
        return id;
    };
    let end = usize::from(u16::from_be_bytes([hi, lo])).min(raw.len());
    if let Some(payload) = raw.get(2..end) {
        for field in payload.split(|b| *b == b';') {
            let Ok(field) = std::str::from_utf8(field) else {
                continue;
            };
            let Some((key, value)) = field.split_once(':') else {
                continue;
            };
            let value = value.trim_matches('\0').trim();
            if value.is_empty() {
                continue;
            }
            match key.trim().to_ascii_uppercase().as_str() {
                "MFG" | "MANUFACTURER" => id.manufacturer = Some(value.to_owned()),
                "MDL" | "MODEL" => id.model = Some(value.to_owned()),
                "SN" | "SERN" | "SERIALNUMBER" => id.serial = Some(value.to_owned()),
                _ => {}
            }
        }
    }
    id
}

#[cfg(test)]
#[path = "../../tests/windows/identity.rs"]
mod identity_tests;

#[cfg(windows)]
pub use platform::WindowsUsbPrintDriver;
#[cfg(windows)]
pub(super) use platform::{binding, printers, Registration};

#[cfg(windows)]
mod platform {
    use super::*;
    use crate::{
        backend::windows_auto::{watch, Binding},
        discovery::device,
        driver::desktop::{claim_with_timeout, io_error},
        UsbConnection, UsbDetail, UsbEndpoint, UsbTransportBackend,
    };
    use allblue_core::{
        ALLBlueDevice, DiscoveryBackend, DiscoverySink, Error, ErrorCode, InboundSink, Result,
    };
    use allblue_pal::windows::{
        wait_overlapped_or_cancel, CancelToken, OverlappedEvent, Win32OverlappedStream,
    };
    use std::{
        ffi::{c_void, OsString},
        fs::OpenOptions,
        io,
        mem::{offset_of, size_of, size_of_val, zeroed},
        os::windows::{
            ffi::OsStringExt,
            fs::OpenOptionsExt,
            io::{AsHandle, AsRawHandle},
        },
        path::{Path, PathBuf},
        ptr::{null, null_mut},
        sync::Arc,
        time::Duration,
    };
    use windows_sys::{
        core::GUID,
        Win32::{
            Devices::{DeviceAndDriverInstallation::*, Usb::GUID_DEVINTERFACE_USB_DEVICE},
            Foundation::{
                ERROR_DEVICE_NOT_CONNECTED, ERROR_INSUFFICIENT_BUFFER, ERROR_IO_PENDING,
                ERROR_NO_MORE_ITEMS,
            },
            Graphics::Printing::{GUID_DEVINTERFACE_USBPRINT, IOCTL_USBPRINT_GET_1284_ID},
            Storage::FileSystem::FILE_FLAG_OVERLAPPED,
            System::IO::{DeviceIoControl, OVERLAPPED},
        },
    };

    #[cfg(target_pointer_width = "32")]
    const _: () = assert!(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() == 6);
    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() == 8);

    pub struct WindowsUsbPrintDriver;
    pub(crate) struct Printer {
        pub device: ALLBlueDevice,
        pub physical_id: String,
        path: PathBuf,
    }

    struct DevInfoSet(HDEVINFO);
    impl Drop for DevInfoSet {
        fn drop(&mut self) {
            // SAFETY: this guard exclusively owns the successful SetupDiGetClassDevsW result.
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    fn set(class: Option<&GUID>, enumerator: Option<&[u16]>, flags: u32) -> Result<DevInfoSet> {
        // SAFETY: class is borrowed, the optional private enumerator is NUL terminated.
        let handle = unsafe {
            SetupDiGetClassDevsW(
                class.map_or(null(), |c| c),
                enumerator.map_or(null(), |s| s.as_ptr()),
                null_mut(),
                flags,
            )
        };
        if handle == -1 {
            Err(io_error(io::Error::last_os_error()))
        } else {
            Ok(DevInfoSet(handle))
        }
    }

    fn instance(node: u32) -> Option<String> {
        let mut buf = [0; MAX_DEVICE_ID_LEN as usize];
        // SAFETY: buf has room for the declared number of UTF-16 code units.
        let result = unsafe { CM_Get_Device_IDW(node, buf.as_mut_ptr(), buf.len() as u32, 0) };
        (result == CR_SUCCESS).then(|| wide(&buf))
    }

    fn wide(buf: &[u16]) -> String {
        String::from_utf16_lossy(&buf[..buf.iter().position(|u| *u == 0).unwrap_or(buf.len())])
    }

    fn identity(node: u32) -> Option<(String, String, UsbDetail)> {
        let id = instance(node)?;
        let (physical_id, detail) = resolve_identity(&id, || {
            let mut parent = 0;
            // SAFETY: parent is writable and node is a device instance from SetupAPI.
            (unsafe { CM_Get_Parent(&mut parent, node, 0) } == CR_SUCCESS)
                .then(|| instance(parent))
                .flatten()
        })?;
        Some((id.to_ascii_uppercase(), physical_id, detail))
    }

    fn detail(set: &DevInfoSet, iface: &SP_DEVICE_INTERFACE_DATA) -> io::Result<(PathBuf, u32)> {
        let mut size = 0;
        // SAFETY: this first call only queries the buffer length for a live interface.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, iface, null_mut(), 0, &mut size, null_mut())
        };
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
            || (size as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>()
        {
            return Err(err);
        }
        let mut storage = vec![0u32; (size as usize).div_ceil(4)];
        let ptr = storage
            .as_mut_ptr()
            .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: zero is valid for these scalar fields; the API requires cbSize on entry.
        let mut info: SP_DEVINFO_DATA = unsafe { zeroed() };
        info.cbSize = size_of_val(&info) as u32;
        // SAFETY: storage is aligned for the ABI header and spans at least size bytes.
        // Both output buffers stay exclusively borrowed until this synchronous call returns.
        let ok = unsafe {
            (*ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            SetupDiGetDeviceInterfaceDetailW(set.0, iface, ptr, size, null_mut(), &mut info)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let offset = offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
        // SAFETY: offset is the ABI start of DevicePath, aligned to u16 even on x86.
        // Read only initialized storage within the byte count supplied to SetupAPI.
        let units = unsafe {
            std::slice::from_raw_parts(
                storage.as_ptr().cast::<u8>().add(offset).cast::<u16>(),
                (size as usize - offset) / 2,
            )
        };
        let end = units
            .iter()
            .position(|u| *u == 0)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok((OsString::from_wide(&units[..end]).into(), info.DevInst))
    }

    fn metadata(path: &Path) -> Option<Ieee1284Id> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)
            .ok()?;
        let event = OverlappedEvent::new().ok()?;
        let cancel = CancelToken::new().ok()?;
        let mut buf = [0u8; 4094];
        // SAFETY: OVERLAPPED starts zeroed with a dedicated live event for this request.
        let mut op: OVERLAPPED = unsafe { zeroed() };
        op.hEvent = event.as_handle().as_raw_handle();
        let mut count = 0;
        // SAFETY: this output-only request borrows op and buf until completion below.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                IOCTL_USBPRINT_GET_1284_ID,
                null(),
                0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
                &mut op,
            )
        };
        if ok == 0 && io::Error::last_os_error().raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return None;
        }
        // SAFETY: the file, private event, op address and buffer remain live through drain.
        let n = unsafe {
            wait_overlapped_or_cancel(
                file.as_handle(),
                &mut op,
                &event,
                &cancel,
                Some(Duration::from_millis(250)),
            )
        }
        .ok()?;
        Some(parse_ieee1284_device_id(buf.get(..n)?))
    }

    pub(crate) fn printers() -> Result<Vec<Printer>> {
        enumerate(None)
    }

    fn enumerate(target: Option<&UsbEndpoint>) -> Result<Vec<Printer>> {
        let set = set(
            Some(&GUID_DEVINTERFACE_USBPRINT),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )?;
        let mut printers = Vec::new();
        for index in 0.. {
            // SAFETY: the output fields are scalar values initialized by SetupAPI.
            let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
            iface.cbSize = size_of_val(&iface) as u32;
            // SAFETY: iface is writable and the GUID and device set remain live.
            if unsafe {
                SetupDiEnumDeviceInterfaces(
                    set.0,
                    null(),
                    &GUID_DEVINTERFACE_USBPRINT,
                    index,
                    &mut iface,
                )
            } == 0
            {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_NO_MORE_ITEMS as i32) {
                    break;
                }
                return Err(io_error(err));
            }
            let (path, node) = match detail(&set, &iface) {
                Ok(pair) => pair,
                Err(err)
                    if err.kind() == io::ErrorKind::NotFound
                        || err.raw_os_error() == Some(ERROR_DEVICE_NOT_CONNECTED as i32) =>
                {
                    continue
                }
                Err(err) => return Err(io_error(err)),
            };
            let Some((id, physical_id, mut usb)) = identity(node) else {
                continue;
            };
            if target.is_some_and(|t| {
                !t.matches_id(&id)
                    || t.vid != usb.vid
                    || t.pid != usb.pid
                    || t.interface_number
                        .is_some_and(|n| n != usb.interface_number.unwrap_or(0))
            }) {
                continue;
            }
            let meta = if target.is_none()
                || (usb.serial_number.is_none()
                    && target.is_some_and(|t| t.serial_number.is_some()))
            {
                metadata(&path).unwrap_or_default()
            } else {
                Ieee1284Id::default()
            };
            usb.serial_number = usb.serial_number.or(meta.serial);
            if target.is_some_and(|t| !t.matches(usb.vid, usb.pid, usb.serial_number.as_deref())) {
                continue;
            }
            let name = match (meta.manufacturer, meta.model) {
                (Some(m), Some(p)) => Some(format!("{m} {p}")),
                (m, p) => m.or(p),
            };
            printers.push(Printer {
                device: device(id, name, usb),
                physical_id,
                path,
            });
        }
        Ok(printers)
    }

    pub(crate) fn binding(endpoint: &UsbEndpoint) -> Option<Binding> {
        let bus = [u16::from(b'U'), u16::from(b'S'), u16::from(b'B'), 0];
        let devices = set(None, Some(&bus), DIGCF_PRESENT | DIGCF_ALLCLASSES).ok()?;
        let mut status = Binding::Absent;
        for index in 0.. {
            // SAFETY: empty scalar output record, with its ABI size initialized below.
            let mut info: SP_DEVINFO_DATA = unsafe { zeroed() };
            info.cbSize = size_of_val(&info) as u32;
            // SAFETY: devices owns a valid set and info is writable.
            if unsafe { SetupDiEnumDeviceInfo(devices.0, index, &mut info) } == 0 {
                return (io::Error::last_os_error().raw_os_error()
                    == Some(ERROR_NO_MORE_ITEMS as i32))
                .then_some(status);
            }
            let Some((id, _, usb)) = identity(info.DevInst) else {
                continue;
            };
            if (endpoint.vid, endpoint.pid) != (usb.vid, usb.pid) {
                continue;
            }
            if !endpoint.matches_id(&id)
                || !endpoint.matches(usb.vid, usb.pid, usb.serial_number.as_deref())
                || endpoint
                    .interface_number
                    .is_some_and(|n| n != usb.interface_number.unwrap_or(0))
            {
                continue;
            }
            status = Binding::Present;
            let mut service = [0u16; 256];
            // SAFETY: SPDRP_SERVICE returns a UTF-16 string within the supplied byte capacity.
            let ok = unsafe {
                SetupDiGetDeviceRegistryPropertyW(
                    devices.0,
                    &info,
                    SPDRP_SERVICE,
                    null_mut(),
                    service.as_mut_ptr().cast(),
                    size_of_val(&service) as u32,
                    null_mut(),
                )
            };
            if ok != 0 && wide(&service).eq_ignore_ascii_case("usbser") {
                return Some(Binding::Serial);
            }
        }
        None
    }

    pub(crate) struct Registration {
        handle: HCMNOTIFICATION,
        sender: Option<Box<async_channel::Sender<()>>>,
    }

    // SAFETY: a registration can be unregistered from any non-callback thread.
    // Moving the guard does not move the boxed callback context.
    unsafe impl Send for Registration {}

    extern "system" fn changed(
        _: HCMNOTIFICATION,
        ctx: *const c_void,
        _: CM_NOTIFY_ACTION,
        _: *const CM_NOTIFY_EVENT_DATA,
        _: u32,
    ) -> u32 {
        // SAFETY: the registration holds this immutable sender until callbacks are drained.
        let sender = unsafe { &*ctx.cast::<async_channel::Sender<()>>() };
        let _ = sender.try_send(());
        0
    }

    impl Registration {
        pub(crate) fn new(sender: async_channel::Sender<()>, printer: bool) -> Result<Self> {
            let sender = Box::new(sender);
            // SAFETY: the ABI requires reserved fields and unused union storage to be zero.
            let mut filter: CM_NOTIFY_FILTER = unsafe { zeroed() };
            filter.cbSize = size_of_val(&filter) as u32;
            filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
            filter.u.DeviceInterface.ClassGuid = if printer {
                GUID_DEVINTERFACE_USBPRINT
            } else {
                GUID_DEVINTERFACE_USB_DEVICE
            };
            let mut handle = null_mut();
            // SAFETY: the filter is valid for this call and sender stays boxed through unregister.
            let result = unsafe {
                CM_Register_Notification(
                    &filter,
                    (&*sender as *const async_channel::Sender<()>).cast(),
                    Some(changed),
                    &mut handle,
                )
            };
            if result != CR_SUCCESS {
                return Err(Error::new(
                    ErrorCode::Io,
                    format!("Register device notification: {result}"),
                ));
            }
            Ok(Self {
                handle,
                sender: Some(sender),
            })
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            // SAFETY: this is the unique registration owner, outside its callback.
            // Successful unregister waits until all callbacks using sender have returned.
            if unsafe { CM_Unregister_Notification(self.handle) } != CR_SUCCESS {
                std::mem::forget(self.sender.take());
            }
        }
    }

    impl UsbTransportBackend for WindowsUsbPrintDriver {
        fn devices(&self) -> Result<Vec<ALLBlueDevice>> {
            Ok(printers()?.into_iter().map(|p| p.device).collect())
        }

        fn start_scan(&self, sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
            watch(sink, false, || WindowsUsbPrintDriver.devices())
        }

        fn connect(
            &self,
            endpoint: &UsbEndpoint,
            sink: Arc<dyn InboundSink>,
        ) -> Result<Arc<dyn UsbConnection>> {
            if endpoint.configuration_value.is_some() || endpoint.alternate_setting.is_some() {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "USB printer driver manages configuration and alternate setting",
                ));
            }
            let options = endpoint.clone();
            let stream = claim_with_timeout(endpoint.open_timeout, move || {
                let printer = enumerate(Some(&options))?
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        Error::new(ErrorCode::NotFound, "No matching USB printer interface")
                    })?;
                Win32OverlappedStream::open(printer.path, true, true).map_err(|e| match e.os_code {
                    Some(code) => io_error(io::Error::from_raw_os_error(code)),
                    None => Error::new(ErrorCode::Io, e.to_string()),
                })
            })?;
            crate::driver::printer_stream::connect(
                stream,
                sink,
                endpoint
                    .channel
                    .write_stall_timeout
                    .unwrap_or(Duration::from_secs(5)),
            )
        }
    }
}
