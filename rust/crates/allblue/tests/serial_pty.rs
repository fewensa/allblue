#![cfg(all(target_os = "linux", not(target_env = "ohos"), feature = "serial"))]
use allblue::{
    serial::{SerialDriver, SerialEndpoint},
    ALLBlue, WriteMode,
};
use nix::{
    poll::{poll, PollFd, PollFlags},
    pty::openpty,
    unistd::ttyname,
};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::fd::AsFd,
    time::Duration,
};

#[test]
fn opens_the_slave_and_exchanges_bytes_in_both_directions() -> Result<(), Box<dyn std::error::Error>>
{
    let pair = openpty(None, None)?;
    let path = ttyname(&pair.slave)?;
    let ch = ALLBlue::open(SerialEndpoint::new(path.to_string_lossy(), 115_200))?;
    assert!(ch.driver_as::<SerialDriver>().is_some());
    let mut master = File::from(pair.master);
    ch.write(b"STATUS?", WriteMode::Default)?;
    assert_eq!(
        poll(
            &mut [PollFd::new(master.as_fd(), PollFlags::POLLIN)],
            2000u16
        )?,
        1
    );
    let mut cmd = [0; 7];
    master.read_exact(&mut cmd)?;
    assert_eq!(&cmd, b"STATUS?");
    master.write_all(b"ok\n")?;
    let io = ch
        .stdio_builder()
        .read_timeout(Some(Duration::from_secs(2)))
        .build();
    let mut line = String::new();
    BufReader::new(io).read_line(&mut line)?;
    assert_eq!(line, "ok\n");
    ch.close()?;
    Ok(())
}
