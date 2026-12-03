//! Run NetworkManager's client with an argv vector and a private credential stream.
use crate::socket_sys::error;
use allblue_core::{Error, ErrorCode, Result};
use std::{
    ffi::{CString, OsStr},
    fs::File,
    io::{self, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    ptr,
    time::Duration,
};

struct Actions(libc::posix_spawn_file_actions_t);

fn check(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}
impl Actions {
    fn new() -> io::Result<Self> {
        let mut actions = MaybeUninit::uninit();
        // SAFETY: init writes the opaque file-actions object on success.
        check(unsafe { libc::posix_spawn_file_actions_init(actions.as_mut_ptr()) })?;
        // SAFETY: init returned success.
        Ok(Self(unsafe { actions.assume_init() }))
    }
    fn redirect(&mut self, from: i32, to: i32) -> io::Result<()> {
        // SAFETY: actions is initialized; both descriptors are numbers for the child.
        check(unsafe { libc::posix_spawn_file_actions_adddup2(&mut self.0, from, to) })
    }
}
impl Drop for Actions {
    fn drop(&mut self) {
        // SAFETY: this object owns the initialized actions.
        unsafe { libc::posix_spawn_file_actions_destroy(&mut self.0) };
    }
}

fn run(
    args: &[&str],
    timeout: Duration,
    secret: Option<&str>,
    cancel: Option<&super::WifiJoinCancellation>,
) -> io::Result<(i32, Vec<u8>)> {
    let seconds = timeout.as_secs().max(1).to_string();
    let mut strings = Vec::new();
    for arg in ["nmcli", "--wait", &seconds, "--terse", "--escape", "no"]
        .into_iter()
        .chain(args.iter().copied())
    {
        strings.push(CString::new(arg)?);
    }
    let argv: Vec<_> = strings
        .iter()
        .map(|s| s.as_ptr().cast_mut())
        .chain([ptr::null_mut()])
        .collect();
    let mut environment = vec![CString::new("LC_ALL=C")?];
    for key in ["PATH", "DBUS_SYSTEM_BUS_ADDRESS"] {
        if let Some(value) = std::env::var_os(key) {
            let mut variable = key.as_bytes().to_vec();
            variable.push(b'=');
            variable.extend_from_slice(OsStr::new(&value).as_bytes());
            environment.push(CString::new(variable)?);
        }
    }
    let envp: Vec<_> = environment
        .iter()
        .map(|s| s.as_ptr().cast_mut())
        .chain([ptr::null_mut()])
        .collect();
    // nmcli reopens /dev/stdin as a password file, which requires a pipe.
    // The validated passphrase and key name fit in one PIPE_BUF write budget.
    let mut pipe = [-1; 2];
    // SAFETY: pipe has space for both returned descriptors.
    if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful pipe2 transfers ownership of both descriptors.
    let (input, mut writer) =
        unsafe { (OwnedFd::from_raw_fd(pipe[0]), File::from_raw_fd(pipe[1])) };
    if let Some(password) = secret {
        writer.write_all(b"802-11-wireless-security.psk:")?;
        writer.write_all(password.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    drop(writer);
    let (mut client, child) = UnixStream::pair()?;
    // Keep the source out of the stdin/stdout/stderr range even in a daemon.
    // SAFETY: fcntl duplicates a live fd and returns a new owned fd on success.
    let fd = unsafe { libc::fcntl(child.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful duplication transferred ownership to this function.
    let source = unsafe { OwnedFd::from_raw_fd(fd) };
    drop(child);
    let mut actions = Actions::new()?;
    actions.redirect(input.as_raw_fd(), 0)?;
    for dest in 1..=2 {
        actions.redirect(source.as_raw_fd(), dest)?;
    }
    if cancel.is_some() {
        client.set_read_timeout(Some(Duration::from_millis(25)))?;
    }
    let mut pid = 0;
    // SAFETY: all strings, null-terminated pointer arrays and actions live through spawn.
    check(unsafe {
        libc::posix_spawnp(
            &mut pid,
            argv[0],
            &actions.0,
            ptr::null(),
            argv.as_ptr(),
            envp.as_ptr(),
        )
    })?;
    drop(source);
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let exchange = loop {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            // SAFETY: the child is still unreaped so this PID cannot have been reused.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
            break Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        match client.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(e) => break Err(e),
        }
    };
    drop(client);
    let mut status = 0;
    loop {
        // SAFETY: pid is our child and status is a writable int.
        if unsafe { libc::waitpid(pid, &mut status, 0) } >= 0 {
            break;
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
    exchange?;
    Ok((
        if libc::WIFEXITED(status) {
            libc::WEXITSTATUS(status)
        } else {
            -1
        },
        bytes,
    ))
}
pub(super) fn nm(args: &[&str], timeout: Duration, secret: Option<&str>) -> Result<String> {
    nm_join(args, timeout, secret, None)
}
pub(super) fn nm_join(
    args: &[&str],
    timeout: Duration,
    secret: Option<&str>,
    cancel: Option<&super::WifiJoinCancellation>,
) -> Result<String> {
    if let Some(cancel) = cancel {
        cancel.check()?;
    }
    if secret.is_some_and(|s| s.len() > 64 || s.contains(['\n', '\r', '\0'])) {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Invalid hotspot passphrase",
        ));
    }
    let (status, bytes) = run(args, timeout, secret, cancel).map_err(|e| {
        if let Some(err) = cancel.and_then(|c| c.check().err()) {
            return err;
        }
        if e.kind() == io::ErrorKind::NotFound {
            Error::new(ErrorCode::Unsupported, "NetworkManager client unavailable")
        } else {
            error(e)
        }
    })?;
    let message = String::from_utf8_lossy(&bytes);
    if status == 0 {
        return Ok(message.into_owned());
    }
    let code = if status == 3 {
        ErrorCode::Timeout
    } else if message.contains("authorized") || message.contains("permission") {
        ErrorCode::Permission
    } else {
        ErrorCode::Io
    };
    Err(Error::new(code, message.trim()))
}
