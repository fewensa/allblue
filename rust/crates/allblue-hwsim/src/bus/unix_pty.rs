//! Raw pseudoterminal pair for testing a serial port through the OS line discipline.
use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
use rustix::termios::{tcgetattr, tcsetattr, OptionalActions};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

pub struct PtyWireHarness {
    master: File,
    slave: PathBuf,
}

impl PtyWireHarness {
    pub fn open() -> io::Result<Self> {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
        #[cfg(target_os = "linux")]
        let flags = flags | OpenptFlags::CLOEXEC;
        let master = openpt(flags)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let name = ptsname(&master, Vec::new())?;
        let mut settings = tcgetattr(&master)?;
        settings.make_raw();
        tcsetattr(&master, OptionalActions::Now, &settings)?;
        Ok(Self {
            master: master.into(),
            slave: std::ffi::OsString::from_vec(name.into_bytes()).into(),
        })
    }

    pub fn slave_path(&self) -> &Path {
        &self.slave
    }

    pub fn master(&self) -> &File {
        &self.master
    }
}
