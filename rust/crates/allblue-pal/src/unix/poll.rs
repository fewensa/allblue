use crate::PalError;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd};
use std::time::Instant;

#[derive(Debug)]
pub struct WakePipe {
    reader: File,
    writer: File,
}

impl WakePipe {
    pub fn new() -> Result<Self, PalError> {
        let mut fds = [-1; 2];
        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "android",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly",
            target_os = "illumos",
            target_os = "solaris"
        ))]
        // SAFETY: pipe2 initializes two fresh descriptors in the supplied array on success.
        let result = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) };
        #[cfg(not(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "android",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly",
            target_os = "illumos",
            target_os = "solaris"
        )))]
        // SAFETY: pipe initializes two fresh descriptors in the supplied array on success.
        let result = unsafe { libc::pipe(fds.as_mut_ptr()) };
        if result < 0 {
            return Err(PalError::from_io(
                "create wake pipe",
                io::Error::last_os_error(),
            ));
        }
        // SAFETY: the successful call transferred ownership of two distinct descriptors.
        let (reader, writer) = unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) };
        #[cfg(not(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "android",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly",
            target_os = "illumos",
            target_os = "solaris"
        )))]
        for file in [&reader, &writer] {
            // SAFETY: each fd is live and newly created; F_SETFD takes integer descriptor flags.
            if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return Err(PalError::from_io(
                    "set close-on-exec on wake pipe",
                    io::Error::last_os_error(),
                ));
            }
            super::set_nonblocking(file.as_fd(), true)?;
        }
        Ok(Self { reader, writer })
    }

    pub fn read_fd(&self) -> BorrowedFd<'_> {
        self.reader.as_fd()
    }

    /// Signals the reader. A full pipe already has a pending wake.
    pub fn wake(&self) -> Result<(), PalError> {
        loop {
            match (&self.writer).write(&[1]) {
                Ok(1) => return Ok(()),
                Ok(_) => return Err(PalError::new("wake pipe made no progress")),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) => return Err(PalError::from_io("signal wake pipe", e)),
            }
        }
    }

    /// Acknowledge pending wakes before starting a new wait.
    pub fn drain(&self) -> Result<(), PalError> {
        let mut buffer = [0; 512];
        loop {
            match (&self.reader).read(&mut buffer) {
                Ok(0) => return Err(PalError::new("wake pipe closed")),
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) => return Err(PalError::from_io("drain wake pipe", e)),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PollOutcome {
    Ready(i16),
    Woken,
    TimedOut,
}

/// Returns device revents (including hangup/error) or a pending wake, giving wakes priority.
/// The wake stays readable until its owner drains it.
pub fn poll_fd_interruptible(
    fd: BorrowedFd<'_>,
    wake_fd: BorrowedFd<'_>,
    events: i16,
    deadline: Option<Instant>,
) -> Result<PollOutcome, PalError> {
    let mut fds = [
        libc::pollfd {
            fd: fd.as_raw_fd(),
            events,
            revents: 0,
        },
        libc::pollfd {
            fd: wake_fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    loop {
        let timeout = deadline.map_or(-1, |end| {
            let ns = end.saturating_duration_since(Instant::now()).as_nanos();
            ns.div_ceil(1_000_000).min(i32::MAX as u128) as i32
        });
        // SAFETY: fds contains two writable pollfd records with live borrowed descriptors.
        let count = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if count < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(PalError::from_io("poll device and wake pipe", error));
            }
        } else if count > 0 {
            if fds.iter().any(|entry| entry.revents & libc::POLLNVAL != 0) {
                return Err(PalError::new("invalid descriptor in poll"));
            }
            return Ok(if fds[1].revents != 0 {
                PollOutcome::Woken
            } else {
                PollOutcome::Ready(fds[0].revents)
            });
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Ok(PollOutcome::TimedOut);
        }
    }
}
