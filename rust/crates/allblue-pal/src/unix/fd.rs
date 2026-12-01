use crate::PalError;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};

pub use std::os::fd::OwnedFd;

/// A device descriptor supplied by a platform owner such as an Android connection.
#[derive(Debug)]
pub enum BorrowedDeviceFd<'a> {
    Borrowed(BorrowedFd<'a>),
    Owned(OwnedFd),
}

impl<'a> BorrowedDeviceFd<'a> {
    pub fn borrow(fd: BorrowedFd<'a>) -> Self {
        Self::Borrowed(fd)
    }

    /// The duplicate may outlive its source and is closed on drop.
    pub fn duplicate(fd: BorrowedFd<'_>) -> Result<BorrowedDeviceFd<'static>, PalError> {
        fd.try_clone_to_owned()
            .map(BorrowedDeviceFd::Owned)
            .map_err(|error| PalError::from_io("duplicate device descriptor", error))
    }
}

impl AsFd for BorrowedDeviceFd<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Self::Borrowed(fd) => *fd,
            Self::Owned(fd) => fd.as_fd(),
        }
    }
}

pub fn set_nonblocking(fd: BorrowedFd<'_>, enabled: bool) -> Result<(), PalError> {
    // SAFETY: fd is live for this call and F_GETFL takes no further argument.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(PalError::from_io(
            "get descriptor status flags",
            io::Error::last_os_error(),
        ));
    }
    let flags = if enabled {
        flags | libc::O_NONBLOCK
    } else {
        flags & !libc::O_NONBLOCK
    };
    // SAFETY: F_SETFL takes integer flags and fd is still borrowed.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags) } < 0 {
        return Err(PalError::from_io(
            "set descriptor status flags",
            io::Error::last_os_error(),
        ));
    }
    Ok(())
}
