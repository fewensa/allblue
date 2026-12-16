use super::fixture::{Daemon, TestResult, ADAPTER};
use super::WAIT;
use allblue_ble::{
    backend::LinuxBluezBackend,
    BleAdapterState::{On, Unknown},
};
use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zbus::{
    blocking::connection::Builder,
    fdo,
    zvariant::{OwnedValue, Value},
};

struct Snapshots(mpsc::Sender<String>, usize);

#[zbus::interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Snapshots {
    fn get_managed_objects(
        &mut self,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> fdo::Result<fdo::ManagedObjects> {
        let sender = header
            .sender()
            .ok_or_else(|| fdo::Error::Failed("Missing sender".into()))?;
        let _ = self.0.send(sender.to_string());
        self.1 += 1;
        if matches!(self.1, 1 | 3) {
            return Err(fdo::Error::NoReply("Transient snapshot failure".into()));
        }
        let properties = HashMap::from([("Powered".into(), OwnedValue::from(true))]);
        let interfaces = HashMap::from([(
            "org.bluez.Adapter1".try_into().map_err(zbus::Error::from)?,
            properties,
        )]);
        Ok(HashMap::from([(
            ADAPTER.try_into().map_err(zbus::Error::from)?,
            interfaces,
        )]))
    }
}

#[test]
fn adapter_watch_retries_snapshots_on_the_same_bus_then_goes_idle() -> TestResult {
    let (_daemon, address) = Daemon::start(None)?;
    let (send, requests) = mpsc::channel();
    let service = Builder::address(address.as_str())?
        .name("org.bluez")?
        .serve_at("/", Snapshots(send, 0))?
        .build()?;
    let watch = LinuxBluezBackend::with_bus_address(address).watch_adapter_state()?;
    let sender = requests.recv_timeout(WAIT)?;
    for round in 0..2 {
        if round == 1 {
            service.emit_signal(
                None::<&str>,
                ADAPTER,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.bluez.Adapter1",
                    HashMap::from([("Powered", Value::from(true))]),
                    Vec::<String>::new(),
                ),
            )?;
            assert_eq!(requests.recv_timeout(WAIT)?, sender);
        }
        assert_eq!(watch.next(WAIT)?, Unknown);
        assert_eq!(watch.next(WAIT)?, On);
        assert_eq!(requests.recv_timeout(WAIT)?, sender);
        assert!(matches!(
            requests.recv_timeout(Duration::from_millis(1200)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
    }
    Ok(())
}

#[test]
fn adapter_watch_drop_does_not_wait_for_reconnect_authentication() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bus");
    let address = format!("unix:path={}", path.display());
    let (daemon, _) = Daemon::start(Some(&address))?;
    let watch = LinuxBluezBackend::with_bus_address(address).watch_adapter_state()?;
    let _ = watch.next(WAIT)?;
    drop(daemon);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    let replacement = UnixListener::bind(path)?;
    replacement.set_nonblocking(true)?;
    let deadline = Instant::now() + WAIT;
    let mut socket = loop {
        match replacement.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(e) => return Err(e.into()),
        }
    };
    socket.set_read_timeout(Some(WAIT))?;
    socket.read_exact(&mut [0u8; 1])?;
    // Keep the handshake stalled until the watch has been dropped.
    let (done, dropped) = mpsc::channel();
    let cleanup = std::thread::spawn(move || {
        drop(watch);
        let _ = done.send(());
    });
    let result = dropped.recv_timeout(Duration::from_millis(500));
    drop(socket);
    cleanup.join().map_err(|_| "Drop panicked")?;
    result?;
    Ok(())
}
