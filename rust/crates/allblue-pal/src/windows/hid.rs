//! SetupAPI enumeration and HID collection queries.
use crate::hid::{Bus, Collection};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io;
use std::mem::{offset_of, size_of, zeroed};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

struct Set(HDEVINFO);
impl Drop for Set {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the successful SetupDiGetClassDevsW result.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn wide(chars: &[u16]) -> String {
    let n = chars.iter().position(|v| *v == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(&chars[..n])
}

fn bus(mut node: u32) -> Bus {
    // The collection itself often uses a HID instance ID. Find its transport ancestor.
    for _ in 0..32 {
        let mut id = [0; 256];
        // SAFETY: the live device node came from SetupAPI or a successful parent query.
        if unsafe { CM_Get_Device_IDW(node, id.as_mut_ptr(), id.len() as u32, 0) } != CR_SUCCESS {
            break;
        }
        let id = wide(&id).to_ascii_uppercase();
        if id.starts_with("BTHLE") {
            return Bus::BleHogp;
        }
        if id.starts_with("BTHENUM\\") {
            return Bus::Bluetooth;
        }
        if id.starts_with("USB\\") {
            return Bus::Usb;
        }
        let mut parent = 0;
        // SAFETY: parent points to a writable DEVINST and node is borrowed for this call.
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            break;
        }
        node = parent;
    }
    Bus::Unknown
}

fn text(
    h: HANDLE,
    read: unsafe extern "system" fn(HANDLE, *mut c_void, u32) -> u8,
) -> Option<String> {
    let mut chars = [0u16; 126];
    // SAFETY: h is live and chars supplies exactly the advertised writable byte count.
    let ok = unsafe { read(h, chars.as_mut_ptr().cast(), size_of_val(&chars) as u32) };
    (ok != 0 && chars[0] != 0).then(|| wide(&chars))
}

fn metadata(path: String, bus: Bus) -> io::Result<Collection> {
    let file = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&path)?;
    let h = file.as_raw_handle();
    // SAFETY: these C output records consist only of integers, and Size is initialized below.
    let (mut attr, mut caps): (HIDD_ATTRIBUTES, HIDP_CAPS) = unsafe { (zeroed(), zeroed()) };
    attr.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
    let mut data = 0;
    // SAFETY: the file outlives both calls, and their output arguments are writable.
    if unsafe { HidD_GetAttributes(h, &mut attr) == 0 || HidD_GetPreparsedData(h, &mut data) == 0 }
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: data was allocated by HidD_GetPreparsedData; consume it and release exactly once.
    let status = unsafe {
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        status
    };
    if status != HIDP_STATUS_SUCCESS {
        return Err(io::Error::other("HID capabilities unavailable"));
    }
    Ok(Collection {
        path,
        bus,
        vid: attr.VendorID,
        pid: attr.ProductID,
        release: attr.VersionNumber,
        page: caps.UsagePage,
        usage: caps.Usage,
        manufacturer: text(h, HidD_GetManufacturerString),
        product: text(h, HidD_GetProductString),
        serial: text(h, HidD_GetSerialNumberString),
        lengths: [
            caps.InputReportByteLength.into(),
            caps.OutputReportByteLength.into(),
            caps.FeatureReportByteLength.into(),
        ],
    })
}

fn detail(set: &Set, iface: &SP_DEVICE_INTERFACE_DATA) -> io::Result<Collection> {
    let mut bytes = 0;
    // SAFETY: the null buffer and zero capacity request the required allocation size.
    unsafe {
        SetupDiGetDeviceInterfaceDetailW(set.0, iface, null_mut(), 0, &mut bytes, null_mut())
    };
    if bytes < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut words = vec![0u32; (bytes as usize).div_ceil(4)];
    let record = words
        .as_mut_ptr()
        .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    // SAFETY: the allocation is dword-aligned and at least cbSize bytes; dev is an integer/pointer record.
    let mut dev: SP_DEVINFO_DATA = unsafe {
        (*record).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        zeroed()
    };
    dev.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
    // SAFETY: both records have valid sizes and writable storage for all returned data.
    if unsafe {
        SetupDiGetDeviceInterfaceDetailW(set.0, iface, record, bytes, null_mut(), &mut dev)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let offset = offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
    // SAFETY: DevicePath is a UTF-16 flexible array in the returned allocation.
    let path = unsafe {
        std::slice::from_raw_parts(
            words.as_ptr().cast::<u16>().add(offset / 2),
            (bytes as usize - offset) / 2,
        )
    };
    metadata(wide(path), bus(dev.DevInst))
}

pub fn devices() -> io::Result<Vec<Collection>> {
    // SAFETY: GUID is an integer record and GetHidGuid fills it.
    let mut guid: GUID = unsafe { zeroed() };
    // SAFETY: guid points to writable memory for exactly one GUID.
    unsafe { HidD_GetHidGuid(&mut guid) };
    // SAFETY: the class GUID is initialized; optional arguments are null.
    let raw = unsafe {
        SetupDiGetClassDevsW(
            &guid,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if raw == -1 {
        return Err(io::Error::last_os_error());
    }
    let set = Set(raw);
    let mut devices = Vec::new();
    for index in 0.. {
        // SAFETY: SetupAPI requires a zeroed output record with cbSize set.
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        iface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        // SAFETY: set stays live, and the output has the required size.
        if unsafe { SetupDiEnumDeviceInterfaces(set.0, null(), &guid, index, &mut iface) } == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NO_MORE_ITEMS as i32) {
                break;
            }
            return Err(err);
        }
        if let Ok(device) = detail(&set, &iface) {
            devices.push(device);
        }
    }
    Ok(devices)
}

pub fn get_feature(handle: BorrowedHandle<'_>, buf: &mut [u8]) -> io::Result<()> {
    let len = u16::try_from(buf.len()).map_err(io::Error::other)?;
    // SAFETY: the handle stays open and the exclusive slice covers len writable bytes.
    if unsafe { HidD_GetFeature(handle.as_raw_handle(), buf.as_mut_ptr().cast(), len.into()) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub fn set_feature(handle: BorrowedHandle<'_>, buf: &[u8]) -> io::Result<()> {
    let len = u16::try_from(buf.len()).map_err(io::Error::other)?;
    // SAFETY: handle and immutable report bytes remain live for the synchronous call.
    if unsafe { HidD_SetFeature(handle.as_raw_handle(), buf.as_ptr().cast(), len.into()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
