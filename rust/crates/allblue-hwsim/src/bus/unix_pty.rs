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
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        let flags = flags | OpenptFlags::CLOEXEC;
        let master = openpt(flags)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let name = ptsname(&master, Vec::new())?;
        let slave = PathBuf::from(std::ffi::OsString::from_vec(name.into_bytes()));
        // macOS exposes the terminal attributes on the slave.
        #[cfg(target_os = "macos")]
        let terminal = &{
            use rustix::fs::{open, Mode, OFlags};
            open(
                &slave,
                OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )?
        };
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        let terminal = &master;
        let mut settings = tcgetattr(terminal)?;
        settings.make_raw();
        tcsetattr(terminal, OptionalActions::Now, &settings)?;
        Ok(Self {
            master: master.into(),
            slave,
        })
    }

    pub fn slave_path(&self) -> &Path {
        &self.slave
    }

    pub fn master(&self) -> &File {
        &self.master
    }
}
