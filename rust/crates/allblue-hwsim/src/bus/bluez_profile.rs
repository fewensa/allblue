use super::linux_vhci_bluez::{BluezBus, BusResult, PERIPHERAL};
use crate::twins::SppRfcommTwin;
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};
use zbus::{
    blocking::{connection::Builder, Connection, Proxy},
    fdo,
    zvariant::{ObjectPath, OwnedFd, OwnedValue, Value},
};
const PROFILE: &str = "/allblue/profile";

#[derive(Default)]
struct Link {
    stream: Option<UnixStream>,
    worker: Option<JoinHandle<()>>,
}
impl Link {
    fn close(&mut self) {
        if let Some(s) = self.stream.take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
struct Profile {
    uuid: String,
    twin: SppRfcommTwin,
    link: Arc<Mutex<Link>>,
}
#[zbus::interface(name = "org.bluez.Profile1")]
impl Profile {
    fn release(&self) {
        if let Ok(mut link) = self.link.lock() {
            link.close();
        }
    }
    fn request_disconnection(&self, _device: ObjectPath<'_>) {
        self.release();
    }
    fn new_connection(
        &self,
        device: ObjectPath<'_>,
        fd: OwnedFd,
        _props: HashMap<String, OwnedValue>,
    ) -> fdo::Result<()> {
        if !device.as_str().starts_with(&format!("{PERIPHERAL}/")) {
            return Err(fdo::Error::Failed("unexpected RFCOMM adapter".into()));
        }
        let mut twin = self.twin.clone();
        twin.connect(&self.uuid)
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let mut link = self
            .link
            .lock()
            .map_err(|_| fdo::Error::Failed("RFCOMM lock poisoned".into()))?;
        link.close();
        let mut stream = UnixStream::from(std::os::fd::OwnedFd::from(fd));
        stream
            .set_nonblocking(false)
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        link.stream = Some(
            stream
                .try_clone()
                .map_err(|e| fdo::Error::Failed(e.to_string()))?,
        );
        link.worker = Some(std::thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 || twin.write_from_host(&buf[..n]).is_err() {
                    break;
                }
                while twin.pending_rx_len() > 0 {
                    let Ok(bytes) = twin.read_to_host(buf.len()) else {
                        return;
                    };
                    if stream.write_all(&bytes).is_err() {
                        return;
                    }
                }
            }
            let _ = stream.shutdown(Shutdown::Both);
        }));
        Ok(())
    }
}

pub struct SppProfile {
    _conn: Connection,
    link: Arc<Mutex<Link>>,
}
impl SppProfile {
    pub fn register(bus: &BluezBus, uuid: &str, twin: SppRfcommTwin) -> BusResult<Self> {
        let conn = Builder::address(bus.address())?.build()?;
        let link = Arc::new(Mutex::new(Link::default()));
        let channel = u16::from(twin.rfcomm_channel());
        conn.object_server().at(
            PROFILE,
            Profile {
                uuid: uuid.into(),
                twin,
                link: link.clone(),
            },
        )?;
        let options = HashMap::from([
            ("Role", Value::from("server")),
            ("Channel", channel.into()),
            ("RequireAuthentication", false.into()),
            ("RequireAuthorization", false.into()),
        ]);
        Proxy::new(
            &conn,
            "org.bluez",
            "/org/bluez",
            "org.bluez.ProfileManager1",
        )?
        .call::<_, _, ()>(
            "RegisterProfile",
            &(ObjectPath::try_from(PROFILE)?, uuid, options),
        )?;
        Ok(Self { _conn: conn, link })
    }
    pub fn disconnect(&self) {
        if let Ok(mut link) = self.link.lock() {
            link.close();
        }
    }
}
impl Drop for SppProfile {
    fn drop(&mut self) {
        self.disconnect();
    }
}
