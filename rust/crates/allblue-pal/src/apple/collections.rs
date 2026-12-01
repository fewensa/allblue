use crate::hid::{Bus, Collection};
use core_foundation::base::{CFType, TCFType};
use core_foundation::number::CFNumber;
use core_foundation::set::{CFSetGetCount, CFSetGetValues};
use core_foundation::string::CFString;
use io_kit_sys::hid::{base::IOHIDDeviceRef, device::*, manager::*};
use io_kit_sys::IORegistryEntryGetRegistryEntryID;
use std::io;
use std::ptr::null;

pub(super) fn manager() -> io::Result<CFType> {
    // SAFETY: null selects the default allocator; zero requests default options.
    let raw = unsafe { IOHIDManagerCreate(null(), 0) };
    if raw.is_null() {
        return Err(io::Error::other("Could not create HID manager"));
    }
    // SAFETY: create transfers one reference; null matching selects all HID devices.
    unsafe {
        IOHIDManagerSetDeviceMatching(raw, null());
        Ok(CFType::wrap_under_create_rule(raw.cast()))
    }
}

fn property(device: IOHIDDeviceRef, key: &str) -> Option<CFType> {
    let name = CFString::new(key);
    // SAFETY: caller provides a retained device and key is live for this call.
    let value = unsafe { IOHIDDeviceGetProperty(device, name.as_concrete_TypeRef()) };
    // SAFETY: the device owns the non-null Get result; retain it before returning.
    (!value.is_null()).then(|| unsafe { CFType::wrap_under_get_rule(value) })
}
pub(super) fn describe(device: IOHIDDeviceRef) -> Option<Collection> {
    let mut id = 0;
    // SAFETY: IOHID owns the device and service; output is writable for one registry ID.
    if unsafe { IORegistryEntryGetRegistryEntryID(IOHIDDeviceGetService(device), &mut id) } != 0 {
        return None;
    }
    let number = |name| property(device, name)?.downcast::<CFNumber>()?.to_i64();
    let text = |name| Some(property(device, name)?.downcast::<CFString>()?.to_string());
    let short = |name| {
        number(name)
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or_default()
    };
    let bus = match text("Transport").as_deref() {
        Some("USB") => Bus::Usb,
        Some("Bluetooth") => Bus::Bluetooth,
        Some("BluetoothLowEnergy") | Some("Bluetooth Low Energy") => Bus::BleHogp,
        _ => Bus::Unknown,
    };
    Some(Collection {
        path: format!("iohid:{id}"),
        vid: short("VendorID"),
        pid: short("ProductID"),
        release: short("VersionNumber"),
        page: short("PrimaryUsagePage"),
        usage: short("PrimaryUsage"),
        bus,
        manufacturer: text("Manufacturer"),
        product: text("Product"),
        serial: text("SerialNumber"),
        lengths: [
            "MaxInputReportSize",
            "MaxOutputReportSize",
            "MaxFeatureReportSize",
        ]
        .map(|k| {
            number(k)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or_default()
        }),
    })
}

pub(super) fn collections() -> io::Result<Vec<(CFType, Collection)>> {
    let manager = manager()?;
    // SAFETY: manager owns a live IOHIDManager. Copy transfers the returned set.
    let raw = unsafe { IOHIDManagerCopyDevices(manager.as_CFTypeRef().cast_mut().cast()) };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: own the set and keep its entries alive while retaining each device.
    let _set = unsafe { CFType::wrap_under_create_rule(raw.cast()) };
    // SAFETY: the immutable set has Count entries; each output fits in values.
    let mut values = vec![null(); unsafe { CFSetGetCount(raw) } as usize];
    // SAFETY: values has space for every pointer in the retained immutable set.
    unsafe { CFSetGetValues(raw, values.as_mut_ptr()) };
    Ok(values
        .into_iter()
        .filter_map(|v| {
            let device = v.cast_mut().cast();
            let info = describe(device)?;
            // SAFETY: the set owns v until this retain completes.
            Some((unsafe { CFType::wrap_under_get_rule(v) }, info))
        })
        .collect())
}
pub fn devices() -> io::Result<Vec<Collection>> {
    Ok(collections()?.into_iter().map(|(_, item)| item).collect())
}
