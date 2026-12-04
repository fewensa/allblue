pub use super::windows_discovery::{
    WindowsClassicDiscoveryOptions, WindowsClassicEvent, WindowsClassicObservation,
    WindowsClassicProvenance, WindowsClassicScan,
};

use crate::{
    config::parse_address, discovery::ScanSink, ClassicBackend, ClassicConnection, ClassicDetail,
    ClassicDevice, ClassicDiscoveryOptions, ClassicEndpoint, Uuid,
};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use allblue_pal::windows::{wait_overlapped_or_cancel, CancelToken, OverlappedEvent};
use std::{
    mem::{size_of, zeroed},
    os::windows::io::{
        AsHandle, AsRawHandle, AsRawSocket, BorrowedHandle, FromRawSocket, OwnedSocket,
    },
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock, PoisonError,
    },
    thread,
    time::Instant,
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::Bluetooth::*,
        Foundation::{GetLastError, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS},
        Networking::WinSock::*,
        System::IO::OVERLAPPED,
    },
};

#[derive(Default)]
pub struct WindowsRfcomm;

fn winsock() -> Result<()> {
    static START: OnceLock<i32> = OnceLock::new();
    let code = *START.get_or_init(|| {
        // SAFETY: WSAStartup initializes the supplied WSADATA. Keep the successful
        // process-wide reference for the lifetime of sockets from this crate.
        unsafe { WSAStartup(0x0202, &mut zeroed()) }
    });
    if code == 0 {
        Ok(())
    } else {
        Err(socket_error(code))
    }
}
fn socket_error(code: i32) -> Error {
    let kind = match code {
        WSAETIMEDOUT => ErrorCode::Timeout,
        WSAEACCES => ErrorCode::Permission,
        WSAEHOSTDOWN | WSAEHOSTUNREACH | WSAECONNREFUSED => ErrorCode::NotFound,
        WSAECONNRESET | WSAENOTCONN | WSAESHUTDOWN | WSAECONNABORTED => ErrorCode::Disconnected,
        _ => ErrorCode::Io,
    };
    Error::new(kind, std::io::Error::from_raw_os_error(code).to_string()).with_os_error(code)
}
fn last_error() -> i32 {
    // SAFETY: reads only the calling thread's last Winsock error.
    unsafe { WSAGetLastError() }
}
fn pal(e: allblue_pal::PalError) -> Error {
    match e.os_code {
        Some(995) => Error::disconnected(),
        Some(n) => socket_error(n),
        None => Error::new(ErrorCode::Io, e.to_string()),
    }
}

impl ClassicBackend for WindowsRfcomm {
    fn devices(&self) -> Result<Vec<ClassicDevice>> {
        enumerate(false)
    }
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        let delivery = Arc::new(ScanDelivery::default());
        let scan = delivery.clone();
        thread::Builder::new()
            .name("classic-inquiry".into())
            .spawn(move || {
                // Each native inquiry is bounded to one 1.28-second unit. A cancelled
                // watcher never dispatches more results or starts another inquiry.
                while !scan.stopped.load(Ordering::Acquire) {
                    match enumerate(true) {
                        Ok(devices) => {
                            for device in devices {
                                if !scan.dispatch(|| sink.found(device)) {
                                    return;
                                }
                            }
                        }
                        Err(error) => {
                            scan.dispatch(|| sink.report_error(error));
                            return;
                        }
                    }
                    // A provider with no radio or cached results can return immediately.
                    thread::park_timeout(std::time::Duration::from_secs(1));
                }
            })
            .map(|worker| Box::new(Inquiry { delivery, worker }) as Box<dyn DiscoveryBackend>)
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))
    }
    fn start_scan_with_options(
        &self,
        sink: Arc<dyn ScanSink>,
        options: ClassicDiscoveryOptions,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        if !options.include_cached {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Windows Classic inquiry cannot guarantee live-only sightings",
            ));
        }
        self.start_scan(sink)
    }
    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
        let deadline = endpoint.deadline()?;
        let address = parse_address(&endpoint.device_id)?;
        winsock()?;
        // SAFETY: AF_BTH accepts SOCK_STREAM/BTHPROTO_RFCOMM with the default provider.
        let raw = unsafe {
            WSASocketW(
                i32::from(AF_BTH),
                SOCK_STREAM,
                BTHPROTO_RFCOMM as i32,
                null(),
                0,
                WSA_FLAG_OVERLAPPED,
            )
        };
        if raw == INVALID_SOCKET {
            return Err(socket_error(last_error()));
        }
        // SAFETY: successful WSASocketW transferred sole ownership to us.
        let socket = unsafe { OwnedSocket::from_raw_socket(raw as _) };
        if endpoint.secure {
            let yes = 1u32;
            for option in [SO_BTH_AUTHENTICATE, SO_BTH_ENCRYPT] {
                // SAFETY: a live socket, pointer to a BOOL-sized value, and matching length.
                if unsafe {
                    setsockopt(
                        raw,
                        SOL_RFCOMM as i32,
                        option as i32,
                        (&raw const yes).cast(),
                        4,
                    )
                } != 0
                {
                    return Err(socket_error(last_error()));
                }
            }
        }
        let channel = endpoint.direct_channel()?;
        let peer = SOCKADDR_BTH {
            addressFamily: AF_BTH,
            btAddr: address.into_iter().fold(0, |v, b| v << 8 | u64::from(b)),
            serviceClassId: GUID::from_u128(if channel.is_some() {
                0
            } else {
                endpoint.spp_uuid.as_u128()
            }),
            port: u32::from(channel.unwrap_or(0)),
        };
        connect_until(raw, &peer, deadline)?;
        Ok(Arc::new(Stream {
            socket,
            stop: CancelToken::new().map_err(pal)?,
        }))
    }
}

fn connect_until(sock: SOCKET, peer: &SOCKADDR_BTH, deadline: Instant) -> Result<()> {
    let event = OverlappedEvent::new().map_err(pal)?;
    let handle = event.as_handle().as_raw_handle();
    // SAFETY: the manual-reset event and socket stay live for the complete connect.
    if unsafe { WSAEventSelect(sock, handle as _, FD_CONNECT as _) } != 0 {
        return Err(socket_error(last_error()));
    }
    // SAFETY: peer is a full packed SOCKADDR_BTH with the correct family and length.
    if unsafe {
        connect(
            sock,
            std::ptr::from_ref(peer).cast(),
            size_of::<SOCKADDR_BTH>() as _,
        )
    } != 0
    {
        let code = last_error();
        if code != WSAEWOULDBLOCK {
            return Err(socket_error(code));
        }
        loop {
            let ms = deadline
                .saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000);
            if ms == 0 {
                return Err(Error::new(ErrorCode::Timeout, "RFCOMM connect timed out"));
            }
            // SAFETY: handle is the live connect event and the array has exactly one entry.
            match unsafe {
                WSAWaitForMultipleEvents(1, &handle, 0, ms.min(u128::from(u32::MAX - 1)) as u32, 0)
            } {
                WSA_WAIT_TIMEOUT => continue,
                0 => {}
                _ => return Err(socket_error(last_error())),
            }
            // SAFETY: the socket and event are associated, and all fields accept zero.
            let mut events: WSANETWORKEVENTS = unsafe { zeroed() };
            // SAFETY: events is writable and correctly sized.
            if unsafe { WSAEnumNetworkEvents(sock, handle as _, &mut events) } != 0 {
                return Err(socket_error(last_error()));
            }
            if events.lNetworkEvents & FD_CONNECT as i32 != 0 {
                let code = events.iErrorCode[FD_CONNECT_BIT as usize];
                if code != 0 {
                    return Err(socket_error(code));
                }
                break;
            }
        }
    }
    // SAFETY: zero mask removes the socket's borrowed event registration before drop.
    if unsafe { WSAEventSelect(sock, 0, 0) } != 0 {
        return Err(socket_error(last_error()));
    }
    Ok(())
}

struct Stream {
    socket: OwnedSocket,
    stop: CancelToken,
}

impl Stream {
    fn transfer(
        &self,
        submit: impl FnOnce(SOCKET, *mut OVERLAPPED, *mut u32) -> i32,
    ) -> Result<usize> {
        let event = OverlappedEvent::new().map_err(pal)?;
        // SAFETY: the reserved fields and offsets of a new OVERLAPPED must be zero.
        let mut op: OVERLAPPED = unsafe { zeroed() };
        op.hEvent = event.as_handle().as_raw_handle();
        let raw = self.socket.as_raw_socket() as SOCKET;
        let mut count = 0;
        let pointer = &raw mut op;
        if submit(raw, pointer, &mut count) == 0 {
            return Ok(count as usize);
        }
        let code = last_error();
        if code != WSA_IO_PENDING {
            return Err(socket_error(code));
        }
        // SAFETY: a Winsock overlapped socket is a waitable I/O handle. Its owner is
        // borrowed until completion; the private event, OVERLAPPED and caller's slice
        // remain at stable addresses until cancellation or successful I/O is drained.
        unsafe {
            wait_overlapped_or_cancel(
                BorrowedHandle::borrow_raw(raw as _),
                pointer,
                &event,
                &self.stop,
                None,
            )
        }
        .map_err(pal)
    }
}

impl ClassicConnection for Stream {
    fn read(&self, bytes: &mut [u8]) -> Result<usize> {
        let buf = WSABUF {
            len: bytes.len().min(u32::MAX as usize) as _,
            buf: bytes.as_mut_ptr(),
        };
        let mut flags = 0;
        self.transfer(|socket, op, count| {
            // SAFETY: buf covers an exclusively borrowed slice. transfer drains pending
            // operations before the buffer or flags can be reclaimed.
            unsafe { WSARecv(socket, &buf, 1, count, &mut flags, op, None) }
        })
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        let buf = WSABUF {
            len: bytes.len().min(u32::MAX as usize) as _,
            buf: bytes.as_ptr().cast_mut(),
        };
        self.transfer(|socket, op, count| {
            // SAFETY: WSASend reads this slice, which stays live through completion.
            unsafe { WSASend(socket, &buf, 1, count, 0, op, None) }
        })
    }
    fn close(&self) -> Result<()> {
        self.stop.cancel().map_err(pal)?;
        // SAFETY: self retains socket ownership; shutdown prevents new transfers.
        unsafe { shutdown(self.socket.as_raw_socket() as _, SD_BOTH) };
        Ok(())
    }
}

#[derive(Default)]
struct ScanDelivery {
    stopped: AtomicBool,
    callback: Mutex<()>,
}

impl ScanDelivery {
    fn dispatch(&self, callback: impl FnOnce()) -> bool {
        let _callback = self.callback.lock().unwrap_or_else(PoisonError::into_inner);
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        callback();
        true
    }
}

struct Inquiry {
    delivery: Arc<ScanDelivery>,
    worker: thread::JoinHandle<()>,
}
impl DiscoveryBackend for Inquiry {
    fn stop(&self) {
        self.delivery.stopped.store(true, Ordering::Release);
        self.worker.thread().unpark();
        // Wait for any callback already in progress, without joining a blocked
        // inquiry or deadlocking a callback that stops its own scan.
        if self.worker.thread().id() != thread::current().id() {
            drop(
                self.delivery
                    .callback
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }
}

struct Search(HBLUETOOTH_DEVICE_FIND);
impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: FindFirstDevice transferred one valid search handle.
        unsafe { BluetoothFindDeviceClose(self.0) };
    }
}

fn enumerate(inquiry: bool) -> Result<Vec<ClassicDevice>> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as _,
        fReturnAuthenticated: 1,
        fReturnRemembered: 1,
        fReturnUnknown: inquiry.into(),
        fReturnConnected: 1,
        fIssueInquiry: inquiry.into(),
        cTimeoutMultiplier: 1,
        hRadio: null_mut(),
    };
    // SAFETY: zero is valid for this Win32 output record before setting dwSize.
    let mut info: BLUETOOTH_DEVICE_INFO = unsafe { zeroed() };
    info.dwSize = size_of::<BLUETOOTH_DEVICE_INFO>() as _;
    // SAFETY: search and info have their required structure sizes.
    let handle = unsafe { BluetoothFindFirstDevice(&search, &mut info) };
    if handle.is_null() {
        // SAFETY: access the calling thread's documented enumeration error.
        let code = unsafe { GetLastError() };
        if code == ERROR_NO_MORE_ITEMS {
            return Ok(vec![]);
        }
        return Err(socket_error(code as _));
    }
    let handle = Search(handle);
    let mut devices = Vec::new();
    loop {
        // SAFETY: info was filled by BluetoothFindFirst/NextDevice; its address
        // union exposes the same 48 bits through ullLong and rgBytes.
        let address = unsafe { info.Address.Anonymous.ullLong }.to_be_bytes();
        let id = address[2..]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        let name_len = info
            .szName
            .iter()
            .position(|&n| n == 0)
            .unwrap_or(info.szName.len());
        devices.push(ClassicDevice {
            id,
            name: (name_len != 0).then(|| String::from_utf16_lossy(&info.szName[..name_len])),
            detail: ClassicDetail {
                class_of_device: Some(info.ulClassofDevice),
                paired: info.fAuthenticated != 0,
                rssi: None,
                spp_uuids: services(&info),
                mfi_protocols: vec![],
            },
        });
        // SAFETY: same search handle and initialized output record for each iteration.
        if unsafe { BluetoothFindNextDevice(handle.0, &mut info) } == 0 {
            // SAFETY: read the thread-local result immediately after enumeration ended.
            let code = unsafe { GetLastError() };
            if code != ERROR_NO_MORE_ITEMS {
                return Err(socket_error(code as _));
            }
            return Ok(devices);
        }
    }
}

fn services(info: &BLUETOOTH_DEVICE_INFO) -> Vec<String> {
    let mut count = 0;
    // SAFETY: null output and zero count query the number of enabled services.
    let status =
        unsafe { BluetoothEnumerateInstalledServices(null_mut(), info, &mut count, null_mut()) };
    if (status != 0 && status != ERROR_MORE_DATA) || count == 0 {
        return vec![];
    }
    let mut ids = vec![GUID::from_u128(0); count as usize];
    // SAFETY: count matches the capacity of initialized GUID slots; info is live.
    if unsafe {
        BluetoothEnumerateInstalledServices(null_mut(), info, &mut count, ids.as_mut_ptr())
    } != 0
    {
        return vec![];
    }
    let mut services = Vec::new();
    for guid in ids.into_iter().take(count as usize) {
        let uuid = Uuid::from_fields(guid.data1, guid.data2, guid.data3, &guid.data4);
        if uuid == crate::SPP_STANDARD_UUID {
            services.insert(0, uuid.to_string());
        } else if uuid.as_bytes()[4..] != crate::SPP_STANDARD_UUID.as_bytes()[4..] {
            services.push(uuid.to_string());
        }
    }
    services
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    const LIMIT: Duration = Duration::from_secs(2);

    struct NoSightings;
    impl ScanSink for NoSightings {
        fn found(&self, _: ClassicDevice) {
            panic!("strict live-only scan must not publish the inquiry batch");
        }
        fn report_error(&self, _: Error) {
            panic!("strict live-only failure must be returned at startup");
        }
    }

    #[test]
    fn live_only_rejects_the_legacy_inquiry_provider() {
        let options = ClassicDiscoveryOptions {
            include_cached: false,
        };
        let result = WindowsRfcomm.start_scan_with_options(Arc::new(NoSightings), options);
        assert!(matches!(result, Err(e) if e.code() == ErrorCode::Unsupported));
    }

    #[test]
    fn stop_fences_in_progress_callback_and_suppresses_later_callbacks() {
        let delivery = Arc::new(ScanDelivery::default());
        let target = delivery.clone();
        let (entered, callback_started) = mpsc::channel();
        let (release, callback_hold) = mpsc::channel();
        let worker = thread::spawn(move || {
            assert!(target.dispatch(|| {
                assert!(entered.send(()).is_ok());
                assert!(callback_hold.recv_timeout(LIMIT).is_ok());
            }));
            assert!(!target.dispatch(|| panic!("callback after stop")));
        });

        let inquiry = Inquiry {
            delivery: delivery.clone(),
            worker,
        };
        assert!(callback_started.recv_timeout(LIMIT).is_ok());
        let (done, stopped) = mpsc::channel();
        let stopper = thread::spawn(move || {
            inquiry.stop();
            assert!(done.send(()).is_ok());
            assert!(inquiry.worker.join().is_ok());
        });
        let until = Instant::now() + LIMIT;
        while !delivery.stopped.load(Ordering::Acquire) {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert!(matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(release.send(()).is_ok());
        assert!(stopped.recv_timeout(LIMIT).is_ok());
        assert!(stopper.join().is_ok());
    }
}
