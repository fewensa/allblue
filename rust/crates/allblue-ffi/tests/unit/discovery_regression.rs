use crate::abi::*;
use crate::device::{allblue_devices_free, metadata::allblue_device_ble_advertisement};
use crate::discovery::*;
use allblue_core::{
    ALLBlueDevice, BleDetail, DeviceDetail, DiscoveryBackend, DiscoverySink, SerialDetail,
    Transport,
};
use std::cell::RefCell;
use std::ffi::{c_void, CStr};
use std::mem::MaybeUninit;
use std::ptr;
use std::sync::Arc;

thread_local! {
    static FIXTURE: RefCell<Option<Vec<ALLBlueDevice>>> = const { RefCell::new(None) };
    static SINK: RefCell<Option<Arc<dyn DiscoverySink>>> = const { RefCell::new(None) };
}

pub(crate) fn fixture() -> Option<Vec<ALLBlueDevice>> {
    FIXTURE.with(|rows| rows.borrow().clone())
}

struct Scan;
impl DiscoveryBackend for Scan {
    fn stop(&self) {
        drop(SINK.with(|sink| sink.borrow_mut().take()));
    }
}

pub(crate) fn start(
    sink: Arc<dyn DiscoverySink>,
    rows: Vec<ALLBlueDevice>,
) -> Box<dyn DiscoveryBackend> {
    for row in rows {
        sink.push_device(row);
    }
    SINK.with(|slot| *slot.borrow_mut() = Some(sink));
    Box::new(Scan)
}

fn ble(id: &str, name: &str) -> ALLBlueDevice {
    ALLBlueDevice {
        id: id.into(),
        name: Some(name.into()),
        transport: Transport::Ble,
        detail: DeviceDetail::Ble(BleDetail {
            local_name: Some("Advertised\0\0".into()),
            manufacturer_data: vec![(42, vec![0, 7])],
            ..Default::default()
        }),
    }
}

fn port() -> ALLBlueDevice {
    ALLBlueDevice {
        id: "port".into(),
        name: Some("\0\0".into()),
        transport: Transport::Serial,
        detail: DeviceDetail::Serial(SerialDetail {
            serial_number: Some("Serial\0padding".into()),
            path: "/dev/example".into(),
            vid: None,
            pid: None,
        }),
    }
}

fn setup() {
    FIXTURE.with(|rows| {
        *rows.borrow_mut() = Some(vec![
            ble("bad\0id", "invalid"),
            ble("ble", "Printer\0\0"),
            port(),
            ble("also\0bad", "invalid"),
        ]);
    });
}

fn read(device: &allblue_device_t) -> String {
    // SAFETY: the conversion returned a live device with an owned, NUL-terminated ID.
    unsafe { CStr::from_ptr(device.id) }
        .to_string_lossy()
        .into_owned()
}

fn check(device: &allblue_device_t) {
    // SAFETY: each checked record is a live device from the C ABI, with fields owned by it.
    unsafe {
        match read(device).as_str() {
            "ble" => {
                assert_eq!(CStr::from_ptr(device.name).to_bytes(), b"Printer");
                let mut ad = MaybeUninit::uninit();
                assert_eq!(allblue_device_ble_advertisement(device, ad.as_mut_ptr()), 0);
                assert_eq!(
                    CStr::from_ptr(ad.assume_init().metadata.local_name).to_bytes(),
                    b"Advertised"
                );
            }
            "port" => {
                assert!(device.name.is_null());
                assert_eq!(CStr::from_ptr(device.serial_number).to_bytes(), b"Serial");
                assert_eq!(CStr::from_ptr(device.path).to_bytes(), b"/dev/example");
            }
            other => panic!("Unexpected device: {other}"),
        }
    }
}

#[test]
fn snapshot_skips_unrepresentable_identifiers() {
    setup();
    let mut list = ptr::null_mut();
    let mut count = 0;
    // SAFETY: both outputs are writable and the original array is freed with its count.
    unsafe {
        assert_eq!(
            allblue_devices(0, None, ptr::null_mut(), &mut list, &mut count),
            0
        );
        assert_eq!(count, 2);
        for row in std::slice::from_raw_parts(list, count) {
            check(row);
        }
        allblue_devices_free(list, count);
    }
}

extern "C" fn collect(device: *const allblue_device_t, ctx: *mut c_void) {
    // SAFETY: discovery calls this synchronously with a borrowed device and collection.
    unsafe {
        check(&*device);
        (*ctx.cast::<Vec<String>>()).push(read(&*device));
    }
}

#[test]
fn push_discovery_delivers_valid_devices() {
    setup();
    let mut received = Vec::<String>::new();
    let mut discoverer = ptr::null_mut();
    // SAFETY: the callback borrows received only until discovery stops.
    unsafe {
        assert_eq!(
            allblue_discover(
                0,
                None,
                Some(collect),
                ptr::from_mut(&mut received).cast(),
                &mut discoverer
            ),
            0
        );
        allblue_discover_stop(discoverer);
    }
    assert_eq!(received, ["ble", "port"]);
}

#[test]
fn pull_discovery_skips_bad_records_and_can_read_after_empty() {
    setup();
    let mut watcher = ptr::null_mut();
    let mut row = ptr::null_mut();
    // SAFETY: handles and returned records are each released once after use.
    unsafe {
        assert_eq!(
            allblue_discover_watcher_open(0, 8, None, ptr::null_mut(), &mut watcher),
            0
        );
        for expected in ["ble", "port"] {
            assert_eq!(allblue_discover_watcher_try_next(watcher, &mut row), 0);
            assert!(!row.is_null());
            assert_eq!(read(&*row), expected);
            check(&*row);
            allblue_devices_free(row, 1);
        }
        assert_eq!(allblue_discover_watcher_try_next(watcher, &mut row), 0);
        assert!(row.is_null());
        SINK.with(|slot| {
            if let Some(sink) = slot.borrow().as_ref() {
                sink.push_device(ble("next", "\0\0"));
            }
        });
        assert_eq!(allblue_discover_watcher_try_next(watcher, &mut row), 0);
        assert!(!row.is_null());
        assert_eq!(read(&*row), "next");
        assert!((*row).name.is_null());
        allblue_devices_free(row, 1);
        allblue_discover_watcher_close(watcher);
    }
}

#[test]
fn late_conversion_errors_reject_the_record_with_owned_fields() {
    let mut ad = ble("id", "Printer");
    if let DeviceDetail::Ble(detail) = &mut ad.detail {
        detail.service_uuids.push("service\0id".into());
    }
    assert!(allblue_device_t::from_core(ad).is_err());
    let mut device = port();
    if let DeviceDetail::Serial(detail) = &mut device.detail {
        detail.path.push_str("\0invalid");
    }
    assert!(allblue_device_t::from_core(device).is_err());
}
