use crate::{
    config::parse_address,
    discovery::{bluez, ScanSink},
    ClassicBackend, ClassicConnection, ClassicDevice, ClassicEndpoint, Uuid,
};
use allblue_core::{DiscoveryBackend, Error, ErrorCode, Result};
use allblue_pal::unix::{poll_fd_interruptible, PollOutcome, WakePipe};
use std::{
    io::{self, Read, Write},
    mem::size_of_val,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::Arc,
    time::Instant,
};

#[derive(Default)]
pub struct LinuxBluez {
    channel: Option<u8>,
}
impl LinuxBluez {
    /// Bypass SDP when the peer's RFCOMM server channel is already known.
    pub fn on_channel(channel: u8) -> Result<Self> {
        if !(1..=30).contains(&channel) {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "RFCOMM channel must be 1 through 30",
            ));
        }
        Ok(Self {
            channel: Some(channel),
        })
    }
}

impl ClassicBackend for LinuxBluez {
    fn devices(&self) -> Result<Vec<ClassicDevice>> {
        bluez::devices()
    }
    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        bluez::start_scan(sink)
    }
    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
        let deadline = endpoint.deadline()?;
        let mut address = parse_address(&endpoint.device_id)?;
        address.reverse(); // Linux bdaddr_t stores the least significant octet first.
        let channel = match if endpoint.rfcomm_channel.is_some() {
            endpoint.direct_channel()?
        } else {
            self.channel
        } {
            Some(channel) => channel,
            None => resolve_sdp(address, endpoint.spp_uuid, deadline)?,
        };
        let stream = Stream::new(libc::SOCK_STREAM, 3)?; // BTPROTO_RFCOMM
        let security: [u8; 2] = [if endpoint.secure { 2 } else { 1 }, 0];
        // SAFETY: BT_SECURITY expects the two byte level/key-size struct; the socket is live.
        let rc = unsafe {
            libc::setsockopt(
                stream.socket.as_raw_fd(),
                libc::SOL_BLUETOOTH,
                4,
                security.as_ptr().cast(),
                2,
            )
        };
        if rc < 0 {
            return Err(os(io::Error::last_os_error()));
        }
        let peer = RfcommAddress {
            family: libc::AF_BLUETOOTH as _,
            address,
            channel,
        };
        stream.connect((&raw const peer).cast(), size_of_val(&peer), deadline)?;
        Ok(Arc::new(stream))
    }
}

#[repr(C)]
struct RfcommAddress {
    family: libc::sa_family_t,
    address: [u8; 6],
    channel: u8,
}
#[repr(C)]
struct L2capAddress {
    family: libc::sa_family_t,
    psm: u16,
    address: [u8; 6],
    cid: u16,
    address_type: u8,
}

fn os(e: io::Error) -> Error {
    let code = match e.kind() {
        io::ErrorKind::PermissionDenied => ErrorCode::Permission,
        io::ErrorKind::TimedOut => ErrorCode::Timeout,
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ErrorCode::NotFound,
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::NotConnected => ErrorCode::Disconnected,
        _ => ErrorCode::Io,
    };
    let err = Error::new(code, e.to_string());
    match e.raw_os_error() {
        Some(n) => err.with_os_error(n),
        None => err,
    }
}
fn pal(e: allblue_pal::PalError) -> Error {
    match e.os_code {
        Some(n) => os(io::Error::from_raw_os_error(n)),
        None => Error::new(ErrorCode::Io, e.to_string()),
    }
}

struct Stream {
    socket: UnixStream,
    stop: WakePipe,
}
impl Stream {
    fn new(kind: i32, protocol: i32) -> Result<Self> {
        // SAFETY: socket takes integer constants and returns a fresh descriptor on success.
        let fd = unsafe {
            libc::socket(
                libc::AF_BLUETOOTH,
                kind | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                protocol,
            )
        };
        if fd < 0 {
            return Err(os(io::Error::last_os_error()));
        }
        // SAFETY: successful socket transferred sole ownership of a connected-capable fd.
        let socket = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
        Ok(Self {
            socket,
            stop: WakePipe::new().map_err(pal)?,
        })
    }
    fn wait(&self, events: i16, deadline: Option<Instant>) -> Result<()> {
        if deadline.is_some_and(|t| t <= Instant::now()) {
            return Err(Error::timeout());
        }
        match poll_fd_interruptible(self.socket.as_fd(), self.stop.read_fd(), events, deadline)
            .map_err(pal)?
        {
            PollOutcome::Ready(_) => Ok(()), // Read/write or SO_ERROR collects the precise outcome, including EOF.
            PollOutcome::Woken => Err(Error::disconnected()),
            PollOutcome::TimedOut => Err(Error::timeout()),
        }
    }
    fn connect(&self, peer: *const libc::sockaddr, size: usize, deadline: Instant) -> Result<()> {
        if Instant::now() >= deadline {
            return Err(Error::timeout());
        }
        // SAFETY: both callers pass a live Linux Bluetooth address with its actual ABI size.
        if unsafe { libc::connect(self.socket.as_raw_fd(), peer, size as _) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::EINPROGRESS | libc::EINTR)) {
            return Err(os(e));
        }
        self.wait(libc::POLLOUT, Some(deadline))?;
        match self.socket.take_error().map_err(os)? {
            Some(e) => Err(os(e)),
            None => Ok(()),
        }
    }
    fn transfer(
        &self,
        events: i16,
        deadline: Option<Instant>,
        mut operation: impl FnMut(&UnixStream) -> io::Result<usize>,
    ) -> Result<usize> {
        loop {
            self.wait(events, deadline)?;
            match operation(&self.socket) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue
                }
                result => return result.map_err(os),
            }
        }
    }
}
impl ClassicConnection for Stream {
    fn read(&self, buffer: &mut [u8]) -> Result<usize> {
        self.transfer(libc::POLLIN, None, |mut s| s.read(buffer))
    }
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        self.transfer(libc::POLLOUT, None, |mut s| s.write(bytes))
    }
    fn close(&self) -> Result<()> {
        self.stop.wake().map_err(pal)
    }
}

fn malformed() -> Error {
    Error::new(ErrorCode::Io, "Invalid SDP service response")
}

/// ServiceSearchAttribute on the SDP L2CAP PSM. Request only ProtocolDescriptorList
/// (0x0004) for records matching the selected UUID.
fn resolve_sdp(address: [u8; 6], uuid: Uuid, deadline: Instant) -> Result<u8> {
    let sdp = Stream::new(libc::SOCK_SEQPACKET, 0)?; // BTPROTO_L2CAP
    let peer = L2capAddress {
        family: libc::AF_BLUETOOTH as _,
        psm: 1u16.to_le(),
        address,
        cid: 0,
        address_type: 0,
    };
    sdp.connect((&raw const peer).cast(), size_of_val(&peer), deadline)?;
    query_service(&sdp, uuid, deadline)
}

fn query_service(sdp: &Stream, uuid: Uuid, deadline: Instant) -> Result<u8> {
    let mut attributes = Vec::new();
    let mut continuation = Vec::new();
    for transaction in 1..=u16::MAX {
        let mut request = vec![0x06];
        request.extend(transaction.to_be_bytes());
        request.extend(((27 + continuation.len()) as u16).to_be_bytes());
        request.extend([0x35, 17, 0x1c]);
        request.extend(uuid.as_bytes());
        // Limit each response to fit the default L2CAP MTU (672 bytes).
        request.extend([0x02, 0x00, 0x35, 3, 0x09, 0, 4, continuation.len() as u8]);
        request.extend(&continuation);
        if sdp.transfer(libc::POLLOUT, Some(deadline), |mut s| s.write(&request))? != request.len()
        {
            return Err(malformed());
        }
        let mut packet = [0; 672];
        let n = sdp.transfer(libc::POLLIN, Some(deadline), |mut s| s.read(&mut packet))?;
        let packet = &packet[..n];
        if n < 8
            || packet[0] != 0x07
            || packet[1..3] != transaction.to_be_bytes()
            || usize::from(u16::from_be_bytes([packet[3], packet[4]])) != n - 5
        {
            return Err(malformed());
        }
        let end = 7 + usize::from(u16::from_be_bytes([packet[5], packet[6]]));
        let (&len, state) = packet
            .get(end..)
            .and_then(|b| b.split_first())
            .ok_or_else(malformed)?;
        if state.len() != usize::from(len) || len > 16 || end == 7 && len != 0 {
            return Err(malformed());
        }
        attributes.extend_from_slice(&packet[7..end]);
        if attributes.len() > 1024 * 1024 {
            return Err(malformed());
        }
        if state.is_empty() {
            return channel_from_records(&attributes);
        }
        continuation = state.to_vec();
    }
    Err(malformed())
}

/// Consume one SDP data element, keeping every nested sequence within its parent.
fn element<'a>(input: &mut &'a [u8]) -> Result<(u8, &'a [u8])> {
    let (&tag, mut rest) = input.split_first().ok_or_else(malformed)?;
    let size = tag & 7;
    let len = if tag == 0 {
        0
    } else if size < 5 {
        1 << size
    } else {
        let width = 1 << (size - 5);
        let (bytes, body) = rest.split_at_checked(width).ok_or_else(malformed)?;
        rest = body;
        bytes.iter().fold(0usize, |n, b| n << 8 | usize::from(*b))
    };
    let (value, tail) = rest.split_at_checked(len).ok_or_else(malformed)?;
    *input = tail;
    Ok((tag >> 3, value))
}
fn sequence<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    match element(input)? {
        (6, body) => Ok(body),
        _ => Err(malformed()),
    }
}
fn channel_from_records(mut attributes: &[u8]) -> Result<u8> {
    let mut records = sequence(&mut attributes)?;
    if !attributes.is_empty() {
        return Err(malformed());
    }
    while !records.is_empty() {
        let mut record = sequence(&mut records)?;
        while !record.is_empty() {
            let id = element(&mut record)?;
            let (kind, mut protocols) = element(&mut record)?;
            if id != (1, &[0, 4][..]) || kind != 6 {
                continue;
            }
            while !protocols.is_empty() {
                let mut descriptor = sequence(&mut protocols)?;
                let (kind, uuid) = element(&mut descriptor)?;
                if kind != 3
                    || !(uuid == [0, 3]
                        || uuid == [0, 0, 0, 3]
                        || uuid
                            == Uuid::from_u128(0x00000003_0000_1000_8000_00805f9b34fb).as_bytes())
                {
                    continue;
                }
                if let (1, [channel @ 1..=30]) = element(&mut descriptor)? {
                    return Ok(*channel);
                }
            }
        }
    }
    Err(Error::new(
        ErrorCode::NotFound,
        "No RFCOMM channel for service UUID",
    ))
}

#[cfg(test)]
#[path = "../../tests/unit/linux.rs"]
mod tests;

pub(crate) fn process_bus(
    bus: &dbus::blocking::SyncConnection,
    stop: &WakePipe,
    mut receive: impl FnMut(dbus::Message),
) -> Result<()> {
    use std::{os::fd::BorrowedFd, time::Duration};
    loop {
        // Messages from synchronous startup calls may already be buffered in libdbus.
        let buffered = bus
            .channel()
            .blocking_pop_message(Duration::ZERO)
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        let again = buffered.is_some();
        if let Some(message) = buffered {
            receive(message);
        }
        if !bus.channel().is_connected() {
            return Err(Error::disconnected());
        }
        let watch = bus.channel().watch();
        let mut events = 0;
        if watch.read {
            events |= libc::POLLIN;
        }
        if watch.write {
            events |= libc::POLLOUT;
        }
        // SAFETY: this thread exclusively owns the private D-Bus connection, whose fd
        // remains live throughout poll; no D-Bus operation runs concurrently.
        let fd = unsafe { BorrowedFd::borrow_raw(watch.fd) };
        if poll_fd_interruptible(fd, stop.read_fd(), events, again.then(Instant::now))
            .map_err(pal)?
            == PollOutcome::Woken
        {
            return Ok(());
        }
    }
}
