mod kernel;
use allblue_hwsim::bus::unix_pty::PtyWireHarness;
use std::{
    env,
    fs::OpenOptions,
    io::{Read, Write},
    process::Command,
    thread,
};

// Require a complete request on the master side as well as an SDK-side match.
fn main() -> kernel::Result<()> {
    let wire = PtyWireHarness::open()?;
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .open(wire.slave_path())?;
    let mut master = wire.master().try_clone()?;
    let peer = thread::spawn(move || -> std::io::Result<()> {
        let mut marker = [0];
        master.read_exact(&mut marker)?;
        assert_eq!(marker, [0xa5]);
        master.write_all(&marker)?;
        let mut payload = [0; 256];
        master.read_exact(&mut payload)?;
        assert_eq!(payload, std::array::from_fn(|i| i as u8));
        master.write_all(&payload)?;
        Ok(())
    });
    let args: Vec<_> = env::args_os().skip(1).collect();
    let driver = args.first().ok_or("missing driver")?;
    let status = Command::new(driver)
        .args(&args[1..])
        .env("VHIL_CASE", "serial")
        .env("VHIL_PTY_PATH", wire.slave_path())
        .status()?;
    drop(slave);
    if !status.success() {
        return Err(format!("driver exited with {status}").into());
    }
    peer.join().map_err(|_| "invalid bytes on master")??;
    kernel::exercise(&args)
}
