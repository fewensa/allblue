use super::{bus, state::Link};
use crate::NotificationHandler;
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::unix::{poll_fd_interruptible, OwnedFd, PollOutcome};
use rustix::{
    io::Errno,
    net::{recv, send, shutdown, RecvFlags, SendFlags, Shutdown},
};
use std::os::fd::AsFd;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::thread::JoinHandle;
use std::time::Instant;

fn poll(fd: &OwnedFd, link: &Link, events: i16, deadline: Option<Instant>) -> Result<i16> {
    match poll_fd_interruptible(fd.as_fd(), link.wake.read_fd(), events, deadline)
        .map_err(bus::io)?
    {
        PollOutcome::Ready(bits) => Ok(bits),
        PollOutcome::Woken => Err(Error::disconnected()),
        PollOutcome::TimedOut => Ok(0),
    }
}

pub(super) fn receive(
    fd: OwnedFd,
    mtu: u16,
    link: Arc<Link>,
    handler: NotificationHandler,
) -> Result<JoinHandle<()>> {
    allblue_core::spawn_worker(
        Some("bluez-notify"),
        Box::new(move || {
            let mut buffer = vec![0; usize::from(mtu).max(23)];
            while let Ok(events) = poll(&fd, &link, libc::POLLIN | libc::POLLRDHUP, None) {
                if events & libc::POLLIN != 0 {
                    match recv(&fd, &mut buffer[..], RecvFlags::DONTWAIT) {
                        Ok((_, 0)) if events & (libc::POLLHUP | libc::POLLRDHUP) != 0 => break,
                        Ok((_, n)) => handler(&buffer[..n]),
                        Err(Errno::INTR | Errno::AGAIN) => continue,
                        Err(_) => break,
                    }
                } else {
                    break;
                }
            }
            link.end(Some(allblue_core::DisconnectReason::new(
                allblue_core::DisconnectKind::Unknown,
            )));
        }),
    )
    .map_err(bus::io)
}

fn writable(fd: &OwnedFd, link: &Link, deadline: Option<Instant>) -> Result<bool> {
    let events = poll(fd, link, libc::POLLOUT, deadline)?;
    if events & (libc::POLLHUP | libc::POLLERR) != 0 {
        return Err(Error::disconnected());
    }
    Ok(events & libc::POLLOUT != 0)
}

pub(super) struct Writer {
    fd: Arc<OwnedFd>,
    retired: Arc<AtomicBool>,
    requests: Option<mpsc::SyncSender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn new(fd: OwnedFd, link: Arc<Link>) -> Result<Self> {
        let fd = Arc::new(fd);
        let poll_fd = fd.clone();
        let retired = Arc::new(AtomicBool::new(false));
        let stopping = retired.clone();
        // Keep one parked worker for the lease. A burst needs only one pending POLLOUT wait.
        let (requests, waits) = mpsc::sync_channel(1);
        let worker = allblue_core::spawn_worker(
            Some("bluez-write-ready"),
            Box::new(move || {
                while waits.recv().is_ok() {
                    let ready = writable(&poll_fd, &link, None);
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    if !matches!(ready, Ok(true)) {
                        link.end(Some(allblue_core::DisconnectReason::new(
                            allblue_core::DisconnectKind::Unknown,
                        )));
                        break;
                    }
                    link.ready();
                }
            }),
        )
        .map_err(bus::io)?;
        Ok(Self {
            fd,
            retired,
            requests: Some(requests),
            worker: Some(worker),
        })
    }

    pub fn ready(&self, link: &Link) -> bool {
        if matches!(writable(&self.fd, link, Some(Instant::now())), Ok(true)) {
            return true;
        }
        if let Some(requests) = &self.requests {
            let _ = requests.try_send(());
        }
        false
    }

    pub fn release(&self) {
        self.retired.store(true, Ordering::Release);
        let _ = shutdown(&self.fd, Shutdown::Both);
    }

    pub fn write(
        &self,
        link: &Link,
        packet: &[u8],
        cancel: &allblue_core::WriteCancellation,
    ) -> Result<usize> {
        loop {
            cancel.check()?;
            match send(&self.fd, packet, SendFlags::NOSIGNAL | SendFlags::DONTWAIT) {
                Ok(n) => return Ok(n),
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => {
                    if writable(
                        &self.fd,
                        link,
                        Some(Instant::now() + std::time::Duration::from_millis(10)),
                    )? {
                        link.ready();
                    }
                }
                Err(Errno::PIPE | Errno::CONNRESET) => return Err(Error::disconnected()),
                Err(Errno::MSGSIZE) => {
                    return Err(Error::new(
                        ErrorCode::PacketTooBig,
                        "GATT packet exceeds the negotiated MTU",
                    ))
                }
                Err(e) => return Err(bus::io(e)),
            }
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.release();
        self.requests.take();
        if let Some(worker) = self.worker.take() {
            bus::join(worker);
        }
    }
}
