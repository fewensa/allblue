use crate::{address_text, mark, record, ProbeResult};
use std::{
    io,
    mem::{offset_of, size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Devices::Bluetooth::*,
    Foundation::{GetLastError, ERROR_NO_MORE_ITEMS, HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub(super) struct Monitor {
    radio: OwnedHandle,
    window: HWND,
    notification: HDEVNOTIFY,
}

impl Monitor {
    pub(super) fn open() -> ProbeResult<Self> {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as _,
        };
        let mut radio = null_mut();
        // SAFETY: params has the documented size and radio is a writable handle slot.
        let search = unsafe { BluetoothFindFirstRadio(&params, &mut radio) };
        if search.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: success transferred the radio handle and an independent search handle.
        let radio = unsafe {
            BluetoothFindRadioClose(search);
            OwnedHandle::from_raw_handle(radio)
        };
        // SAFETY: null requests the current executable's module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = windows::core::w!("AllblueClassicProbe");
        let descriptor = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            // SAFETY: zero is valid for the remaining style, handle and length fields.
            ..unsafe { zeroed() }
        };
        // SAFETY: the class name and callback are valid for the lifetime of the window.
        if unsafe { RegisterClassW(&descriptor) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: create a hidden top-level window of the class registered above.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let filter = DEV_BROADCAST_HANDLE {
            dbch_size: size_of::<DEV_BROADCAST_HANDLE>() as _,
            dbch_devicetype: DBT_DEVTYP_HANDLE,
            dbch_handle: radio.as_raw_handle(),
            // SAFETY: zero initializes the unused handle, GUID, payload, and scalar fields.
            ..unsafe { zeroed() }
        };
        // SAFETY: window and radio remain open for the entire registration.
        let notification = unsafe {
            RegisterDeviceNotificationW(
                window,
                (&raw const filter).cast(),
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        };
        if notification.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: the current thread created the window and still owns it.
            unsafe { DestroyWindow(window) };
            return Err(error.into());
        }

        mark("radio_notifications_registered");
        Ok(Self {
            radio,
            window,
            notification,
        })
    }

    pub(super) fn clone_radio(&self) -> io::Result<OwnedHandle> {
        self.radio.try_clone()
    }

    pub(super) fn pump_until(&self, end: Instant) {
        while let Some(remaining) = end.checked_duration_since(Instant::now()) {
            // SAFETY: the count is zero, so this waits only for queued Windows messages.
            unsafe {
                MsgWaitForMultipleObjectsEx(
                    0,
                    null(),
                    remaining.as_millis().max(1) as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            }
            // SAFETY: zeroed MSG is a valid output buffer for PeekMessageW.
            let mut msg: MSG = unsafe { zeroed() };
            // SAFETY: this window is live and was created on the current thread.
            if unsafe { PeekMessageW(&mut msg, self.window, 0, 0, PM_REMOVE) } != 0 {
                // SAFETY: PeekMessageW initialized msg for dispatch on the window thread.
                unsafe { DispatchMessageW(&msg) };
            }
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: both handles are live and owned by this thread. Release registration first.
        unsafe {
            UnregisterDeviceNotification(self.notification);
            DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DEVICECHANGE && wparam == DBT_CUSTOMEVENT as usize && lparam != 0 {
        let at = Instant::now();
        let header = lparam as *const DEV_BROADCAST_HDR;
        // SAFETY: Windows passes a pointer to a DEV_BROADCAST_HDR for DBT_CUSTOMEVENT.
        let header = unsafe { header.read_unaligned() };
        let size = header.dbch_size as usize;
        if header.dbch_devicetype == DBT_DEVTYP_HANDLE && size >= size_of::<DEV_BROADCAST_HANDLE>()
        {
            // SAFETY: the validated header identifies a complete handle notification.
            let event = unsafe { (lparam as *const DEV_BROADCAST_HANDLE).read_unaligned() };
            let guid = event.dbch_eventguid;
            let in_range = GUID_BLUETOOTH_RADIO_IN_RANGE;
            let offset = offset_of!(DEV_BROADCAST_HANDLE, dbch_data);
            if guid.data1 == in_range.data1
                && guid.data2 == in_range.data2
                && guid.data3 == in_range.data3
                && guid.data4 == in_range.data4
                && size >= offset + size_of::<BTH_RADIO_IN_RANGE>()
            {
                // SAFETY: the range event contains this many bytes, possibly unaligned.
                let event = unsafe {
                    ((lparam as *const u8).add(offset) as *const BTH_RADIO_IN_RANGE)
                        .read_unaligned()
                };
                let info = event.deviceInfo;
                let flags = info.flags;
                let address = info.address;
                let class = info.classOfDevice;
                let previous = event.previousDeviceFlags;
                record(
                    at,
                    format!(
                        "radio_in_range address={} flags={flags:#010x} previous={previous:#010x} class={class:#08x}",
                        address_text(address)
                    ),
                );
            }
        }
    }
    // SAFETY: forward the untouched message arguments to the default window procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

pub(super) fn inquire(radio: OwnedHandle) {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as _,
        fReturnAuthenticated: 1,
        fReturnRemembered: 1,
        fReturnUnknown: 1,
        fReturnConnected: 1,
        fIssueInquiry: 1,
        cTimeoutMultiplier: 1,
        hRadio: radio.as_raw_handle(),
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as _,
        // SAFETY: zero initializes all fields of the output record.
        ..unsafe { zeroed() }
    };
    mark("bluetooth_find_first_device_enter");
    // SAFETY: matching sizes and the worker owns the radio handle.
    let search = unsafe { BluetoothFindFirstDevice(&params, &mut info) };
    // SAFETY: GetLastError is read on the same thread immediately after failure.
    let error = search.is_null().then(|| unsafe { GetLastError() });
    mark(format!(
        "bluetooth_find_first_device_return error={error:?}"
    ));
    if search.is_null() {
        return;
    }
    loop {
        // SAFETY: the successful call populated the Bluetooth address union.
        let address = unsafe { info.Address.Anonymous.ullLong };
        let seen = info.stLastSeen;
        mark(format!(
            "win32_batch_row address={} paired={} last_seen={:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
            address_text(address),
            info.fAuthenticated != 0,
            seen.wYear,
            seen.wMonth,
            seen.wDay,
            seen.wHour,
            seen.wMinute,
            seen.wSecond,
            seen.wMilliseconds,
        ));
        // SAFETY: search is live and info is an initialized output buffer.
        if unsafe { BluetoothFindNextDevice(search, &mut info) } == 0 {
            // SAFETY: the immediately preceding call failed on this thread.
            let code = unsafe { GetLastError() };
            if code != ERROR_NO_MORE_ITEMS {
                mark(format!("bluetooth_find_next_device_error code={code}"));
            }
            break;
        }
    }
    // SAFETY: FindFirstDevice transferred the live search handle.
    unsafe { BluetoothFindDeviceClose(search) };
    mark("bluetooth_find_device_batch_end");
}
