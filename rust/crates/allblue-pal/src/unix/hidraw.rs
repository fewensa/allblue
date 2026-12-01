//! Linux hidraw descriptor and feature-report ioctls.
use crate::PalError;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};

const HID: u32 = b'H' as u32;

#[repr(C)]
struct Descriptor {
    size: u32,
    bytes: [u8; 4096],
}

fn checked(ret: libc::c_int, context: &'static str) -> Result<usize, PalError> {
    usize::try_from(ret).map_err(|_| PalError::from_io(context, io::Error::last_os_error()))
}

pub fn report_descriptor(fd: BorrowedFd<'_>) -> Result<Vec<u8>, PalError> {
    let mut size: libc::c_int = 0;
    checked(
        // SAFETY: fd is borrowed and the request writes exactly one C int.
        unsafe { libc::ioctl(fd.as_raw_fd(), libc::_IOR::<libc::c_int>(HID, 1), &mut size) },
        "get HID descriptor size",
    )?;
    if !(1..=4096).contains(&size) {
        return Err(PalError::new("invalid HID descriptor size"));
    }
    let mut report = Descriptor {
        size: size as u32,
        bytes: [0; 4096],
    };
    checked(
        // SAFETY: the C-layout record matches hidraw_report_descriptor, and size fits its array.
        unsafe {
            libc::ioctl(
                fd.as_raw_fd(),
                libc::_IOR::<Descriptor>(HID, 2),
                &mut report,
            )
        },
        "get HID descriptor",
    )?;
    Ok(report.bytes[..size as usize].to_vec())
}

// The request size field starts at bit 16. Use libc for the architecture's
// direction bits and limit the length to fit even the 13-bit size ABI.
fn feature(fd: BorrowedFd<'_>, number: u32, frame: &mut [u8]) -> Result<usize, PalError> {
    if frame.is_empty() || frame.len() > 8191 {
        return Err(PalError::new("invalid HID feature frame length"));
    }
    let request = libc::_IOWR::<()>(HID, number) | ((frame.len() as u32) << 16) as libc::Ioctl;
    let count = checked(
        // SAFETY: both private requests encode the exact length of this live mutable buffer.
        unsafe { libc::ioctl(fd.as_raw_fd(), request, frame.as_mut_ptr()) },
        "transfer HID feature report",
    )?;
    if count > frame.len() {
        return Err(PalError::new("invalid HID feature response length"));
    }
    Ok(count)
}

/// The caller supplies the report number in byte zero for both operations.
pub fn get_feature(fd: BorrowedFd<'_>, frame: &mut [u8]) -> Result<usize, PalError> {
    feature(fd, 7, frame)
}

pub fn send_feature(fd: BorrowedFd<'_>, frame: &mut [u8]) -> Result<usize, PalError> {
    feature(fd, 6, frame)
}
