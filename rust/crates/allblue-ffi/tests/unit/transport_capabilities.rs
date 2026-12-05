use super::access::{
    allblue_access_request_t, allblue_access_result_free, allblue_access_result_message,
    allblue_access_result_status, allblue_access_status, allblue_endpoint_t,
    allblue_open_with_options, allblue_request_access,
};
use crate::{boundary::*, discovery::*};
use allblue_core::Transport;
use std::{ffi::CStr, ptr};

#[test]
fn transport_capabilities_mask_matches_features_and_target() {
    let desktop = cfg!(any(windows, target_os = "linux", target_os = "macos"));
    let android = cfg!(target_os = "android");
    let radio = desktop || android || cfg!(target_vendor = "apple");
    let expected = (u32::from(cfg!(feature = "ble") && radio) << 1)
        | (u32::from(cfg!(feature = "classic") && radio) << 2)
        | (u32::from(cfg!(feature = "usb") && (desktop || android)) << 3)
        | (u32::from(cfg!(feature = "serial") && desktop) << 4)
        | (u32::from(cfg!(feature = "net")) << 5);
    assert_eq!(allblue_supported_transports(), expected);
    assert_eq!(
        allblue_sdk::supports_transport(Transport::All),
        expected != 0
    );

    let supported = allblue_sdk::supported_transports();
    assert_eq!(supported.len(), expected.count_ones() as usize);
    for kind in Transport::CONCRETE {
        assert_eq!(
            supported.contains(&kind),
            expected & (1 << kind as u32) != 0
        );
    }
}

#[test]
fn transport_capabilities_device_and_watcher_use_available_transports() {
    let mask = allblue_supported_transports();
    let mut list = ptr::null_mut();
    let mut count = 0;
    let mut watcher = ptr::null_mut();
    // SAFETY: all ABI output slots are writable. Each owned pointer is freed once.
    unsafe {
        let status = allblue_devices(0, None, ptr::null_mut(), &mut list, &mut count);
        if mask == 0 {
            assert_eq!(status, -7);
            assert!(list.is_null());
        } else {
            assert_eq!(status, 0);
            if count > 0 {
                for item in std::slice::from_raw_parts(list, count) {
                    assert_ne!(mask & (1 << item.transport), 0);
                }
            }
            crate::device::allblue_devices_free(list, count);
        }
        let status = allblue_discover_watcher_open(0, 4, None, ptr::null_mut(), &mut watcher);
        if mask == 0 {
            assert_eq!(status, -7);
            assert!(watcher.is_null());
        } else {
            assert_eq!(status, 0);
            allblue_discover_watcher_close(watcher);
        }
    }
}

#[test]
fn transport_capabilities_explicitly_missing_transports_return_diagnostics() {
    for kind in Transport::CONCRETE {
        if allblue_sdk::supports_transport(kind) {
            continue;
        }
        let selector = kind as i32;
        let endpoint = allblue_endpoint_t {
            struct_size: size_of::<allblue_endpoint_t>() as u32,
            kind: selector,
            options: ptr::null(),
        };
        let request = allblue_access_request_t {
            struct_size: size_of::<allblue_access_request_t>() as u32,
            operation: 1,
            transport: selector,
            endpoint: ptr::null(),
            control: ptr::null(),
            challenge: None,
            user_data: ptr::null_mut(),
        };
        let check_message = |message: &str| {
            assert!(message.contains(kind.name()), "{message}");
            if allblue_core::DiscoveryCapabilities::target_supports(kind) {
                assert!(
                    message.contains("not included in this ALLBlue build"),
                    "{message}"
                );
                assert!(message.contains("available:"), "{message}");
                for available in allblue_sdk::supported_transports() {
                    assert!(message.contains(available.name()), "{message}");
                }
            } else {
                assert!(message.contains("not supported on "), "{message}");
                assert!(!message.contains("package"), "{message}");
            }
        };
        // SAFETY: descriptors are initialized and all writable pointers outlive the calls.
        unsafe {
            let mut list = ptr::null_mut();
            let mut count = 0;
            assert_eq!(
                allblue_devices(selector, None, ptr::null_mut(), &mut list, &mut count),
                -7
            );
            check_message(&CStr::from_ptr(allblue_last_error_message()).to_string_lossy());

            let mut watcher = ptr::null_mut();
            assert_eq!(
                allblue_discover_watcher_open(selector, 1, None, ptr::null_mut(), &mut watcher),
                -7
            );
            check_message(&CStr::from_ptr(allblue_last_error_message()).to_string_lossy());

            // Android can open an explicit USB serial endpoint with a descriptor or host ID.
            if !(cfg!(all(target_os = "android", feature = "serial")) && kind == Transport::Serial)
            {
                let mut channel = ptr::null_mut();
                assert_eq!(
                    allblue_open_with_options(&endpoint, ptr::null(), &mut channel),
                    -7
                );
                check_message(&CStr::from_ptr(allblue_last_error_message()).to_string_lossy());
            }
            let mut requests = vec![request];
            if !(cfg!(all(target_os = "android", feature = "serial")) && kind == Transport::Serial)
            {
                requests.push(allblue_access_request_t {
                    operation: 2,
                    endpoint: &endpoint,
                    ..request
                });
            }
            for request in &requests {
                for evaluate in [allblue_access_status, allblue_request_access] {
                    let mut receipt = ptr::null_mut();
                    assert_eq!(evaluate(request, &mut receipt), 0);
                    assert_eq!(allblue_access_result_status(receipt), 6);
                    let message = allblue_access_result_message(receipt);
                    assert!(!message.is_null());
                    check_message(&CStr::from_ptr(message).to_string_lossy());
                    allblue_access_result_free(receipt);
                }
            }
        }
    }
}

#[cfg(not(target_os = "ios"))]
#[test]
fn transport_capabilities_operation_requiring_ios_reports_os_limitation() {
    assert_eq!(
        crate::accessory::allblue_classic_show_accessory_picker(1),
        -7
    );
    // SAFETY: the error string is valid until the next boundary call on this thread.
    let message = unsafe { CStr::from_ptr(allblue_last_error_message()) }.to_string_lossy();
    assert!(message.contains("not supported on "), "{message}");
    assert!(!message.contains("package"), "{message}");
}
