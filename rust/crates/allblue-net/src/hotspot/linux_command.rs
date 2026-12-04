//! Run NetworkManager's client with an argv vector and a private credential stream.
use crate::socket_sys::error;
use allblue_core::{Error, ErrorCode, Result};
use std::{
    ffi::CString,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    ptr,
    time::Duration,
};

struct Child<'a> {
    paths: &'a [CString],
    argv: &'a [*const libc::c_char],
    envp: &'a [*const libc::c_char],
    input: RawFd,
    output: RawFd,
    exec_error: RawFd,
    supervisor: libc::pid_t,
    worker_stack: *mut libc::c_void,
}

fn cloexec_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut pipe = [-1; 2];
    // SAFETY: pipe has space for both returned descriptors.
    if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful pipe2 transfers ownership of both descriptors.
    Ok(unsafe { (OwnedFd::from_raw_fd(pipe[0]), OwnedFd::from_raw_fd(pipe[1])) })
}

fn above_stdio(fd: OwnedFd) -> io::Result<OwnedFd> {
    if fd.as_raw_fd() > 2 {
        return Ok(fd);
    }
    // SAFETY: fd is live and a successful fcntl returns a new owned descriptor.
    let copy = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ownership of the new descriptor was transferred to this function.
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

fn wait(pid: libc::pid_t, options: i32) -> io::Result<i32> {
    let mut status = 0;
    loop {
        // SAFETY: status is writable and pid identifies the child to reap.
        if unsafe { libc::waitpid(pid, &mut status, options) } >= 0 {
            return Ok(status);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn exec_error(fd: RawFd, error: i32) -> i32 {
    let bytes = error.to_ne_bytes();
    // SAFETY: fd is the live error pipe and bytes is readable for one PIPE_BUF write.
    unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
    126
}

fn errno() -> i32 {
    io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(libc::EIO)
}

extern "C" fn run_child(arg: *mut libc::c_void) -> i32 {
    // SAFETY: clone copied the address space and arg points to an initialized Child.
    let child = unsafe { &*arg.cast::<Child<'_>>() };
    // SAFETY: these async-signal-safe operations act only on the command child.
    unsafe {
        if libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGKILL as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
        ) < 0
        {
            return exec_error(child.exec_error, errno());
        }
        if libc::getppid() != child.supervisor {
            return 126;
        }
        if libc::dup2(child.input, 0) < 0
            || libc::dup2(child.output, 1) < 0
            || libc::dup2(child.output, 2) < 0
        {
            return exec_error(child.exec_error, errno());
        }
        let mut error = libc::ENOENT;
        for path in child.paths {
            libc::execve(path.as_ptr(), child.argv.as_ptr(), child.envp.as_ptr());
            match errno() {
                libc::ENOENT | libc::ENOTDIR => {}
                libc::EACCES => error = libc::EACCES,
                other => return exec_error(child.exec_error, other),
            }
        }
        exec_error(child.exec_error, error)
    }
}

extern "C" fn supervise(arg: *mut libc::c_void) -> i32 {
    // SAFETY: clone copied the address space, including the initialized child context
    // and both private stacks. The supervisor never executes a replacement image.
    unsafe {
        let child = &mut *arg.cast::<Child<'_>>();
        child.supervisor = libc::getpid();
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = libc::SIG_DFL;
        if libc::sigemptyset(&mut action.sa_mask) < 0
            || libc::sigaction(libc::SIGCHLD, &action, ptr::null_mut()) < 0
        {
            return exec_error(child.exec_error, errno());
        }
        let pid = libc::clone(run_child, child.worker_stack, libc::SIGCHLD, arg);
        if pid < 0 {
            return exec_error(child.exec_error, errno());
        }
        libc::close(child.exec_error);
        match wait(pid, 0) {
            Ok(status) if libc::WIFEXITED(status) => libc::WEXITSTATUS(status),
            _ => 255,
        }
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
        .map(|s| s.as_ptr())
        .chain([ptr::null()])
        .collect();
    let path = std::env::var_os("PATH");
    let paths = path.as_deref().map_or_else(
        || vec![PathBuf::from("/bin"), PathBuf::from("/usr/bin")],
        |path| std::env::split_paths(path).collect(),
    );
    let paths: Vec<_> = paths
        .iter()
        .map(|dir| CString::new(Path::join(dir, "nmcli").as_os_str().as_bytes()))
        .collect::<std::result::Result<_, _>>()?;
    let mut environment = vec![CString::new("LC_ALL=C")?];
    for key in ["PATH", "DBUS_SYSTEM_BUS_ADDRESS"] {
        let value = if key == "PATH" {
            path.clone()
        } else {
            std::env::var_os(key)
        };
        if let Some(value) = value {
            let mut variable = key.as_bytes().to_vec();
            variable.push(b'=');
            variable.extend_from_slice(value.as_bytes());
            environment.push(CString::new(variable)?);
        }
    }
    let envp: Vec<_> = environment
        .iter()
        .map(|s| s.as_ptr())
        .chain([ptr::null()])
        .collect();
    // nmcli reopens /dev/stdin as a password file, which requires a pipe.
    // The validated passphrase and key name fit in one PIPE_BUF write budget.
    let (input, writer) = cloexec_pipe()?;
    let mut writer = File::from(writer);
    if let Some(password) = secret {
        writer.write_all(b"802-11-wireless-security.psk:")?;
        writer.write_all(password.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    drop(writer);
    let (mut client, output) = UnixStream::pair()?;
    let input = above_stdio(input)?;
    let output = above_stdio(output.into())?;
    let (exec_read, exec_write) = cloexec_pipe()?;
    let exec_write = above_stdio(exec_write)?;
    if cancel.is_some() {
        client.set_read_timeout(Some(Duration::from_millis(25)))?;
    }
    let mut supervisor_stack = vec![0_u128; 4096];
    let mut worker_stack = vec![0_u128; 4096];
    let mut child = Child {
        paths: &paths,
        argv: &argv,
        envp: &envp,
        input: input.as_raw_fd(),
        output: output.as_raw_fd(),
        exec_error: exec_write.as_raw_fd(),
        supervisor: 0,
        worker_stack: worker_stack
            .as_mut_ptr()
            .wrapping_add(worker_stack.len())
            .cast(),
    };
    let stack = supervisor_stack
        .as_mut_ptr()
        .wrapping_add(supervisor_stack.len());
    // SAFETY: each child has a private address space with its own aligned stack
    // and a valid copy of child. Exit signal zero keeps the supervisor out of wait().
    let pid = unsafe {
        libc::clone(
            supervise,
            stack.cast(),
            0,
            (&mut child as *mut Child).cast(),
        )
    };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    drop(output);
    drop(exec_write);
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
    let status = wait(pid, libc::__WCLONE)?;
    exchange?;
    let mut failure = [0; size_of::<i32>()];
    let mut startup = File::from(exec_read);
    if startup.read(&mut failure[..1])? != 0 {
        startup.read_exact(&mut failure[1..])?;
        return Err(io::Error::from_raw_os_error(i32::from_ne_bytes(failure)));
    }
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
