use crate::socket_sys::{error, poll};
use allblue_core::{ConnectionState, Error, InboundSink, Result};
use socket2::Socket;
use std::{
    io::{self, Read},
    net::{Shutdown, SocketAddr},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

struct State {
    closed: AtomicBool,
    wait_write: AtomicBool,
}
pub(super) struct SocketIo {
    socket: Mutex<Option<Arc<Socket>>>,
    state: Arc<State>,
    destination: Option<SocketAddr>,
}
impl SocketIo {
    pub(super) fn start(
        s: Socket,
        sink: Arc<dyn InboundSink>,
        datagram: bool,
        destination: Option<SocketAddr>,
    ) -> Result<Self> {
        #[cfg(target_os = "android")]
        let locks = crate::hotspot::android::locks(
            destination.is_some_and(|addr| addr.ip().is_multicast()),
        )?;
        let socket = Arc::new(s);
        let reader = socket.clone();
        let state = Arc::new(State {
            closed: AtomicBool::new(false),
            wait_write: AtomicBool::new(false),
        });
        let worker = state.clone();
        std::thread::Builder::new()
            .spawn(move || {
                #[cfg(target_os = "android")]
                let _locks = locks;
                // Receive even datagrams above the preferred transmit MTU intact.
                let mut buf = vec![0; if datagram { 65535 } else { 16384 }];
                while !worker.closed.load(Ordering::Acquire) {
                    let events = match poll(
                        &reader,
                        true,
                        worker.wait_write.load(Ordering::Acquire),
                        Duration::from_millis(25),
                    ) {
                        Ok(e) => e,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    if worker.closed.load(Ordering::Acquire) {
                        break;
                    }
                    if events.write && worker.wait_write.swap(false, Ordering::AcqRel) {
                        sink.notify_write_ready()
                    }
                    if events.read {
                        match (&*reader).read(&mut buf) {
                            Ok(0) if !datagram => break,
                            Ok(n) => {
                                sink.push_data(&buf[..n]);
                                continue;
                            }
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                                ) =>
                            {
                                continue
                            }
                            Err(_) => break,
                        }
                    }
                    if events.failed {
                        break;
                    }
                }
                sink.notify_state_changed(ConnectionState::Disconnected);
            })
            .map_err(error)?;
        Ok(Self {
            socket: Mutex::new(Some(socket)),
            state,
            destination,
        })
    }
    pub(super) fn socket(&self) -> Result<Arc<Socket>> {
        self.socket
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(Error::disconnected)
    }
    pub(super) fn ready(&self) -> bool {
        let Ok(s) = self.socket() else { return false };
        // Arm first so a concurrent writable edge cannot be lost.
        self.state.wait_write.store(true, Ordering::Release);
        poll(&s, false, true, Duration::ZERO).is_ok_and(|e| e.write)
    }
    pub(super) fn write(&self, data: &[u8]) -> Result<usize> {
        let s = self.socket()?;
        loop {
            if self.state.closed.load(Ordering::Acquire) {
                return Err(Error::disconnected());
            }
            let result = match self.destination {
                Some(addr) => s.send_to(data, &addr.into()),
                None => s.send(data),
            };
            match result {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    poll(&s, false, true, Duration::from_millis(25)).map_err(error)?;
                }
                r => return r.map_err(error),
            }
        }
    }
    pub(super) fn close(&self) {
        self.state.closed.store(true, Ordering::Release);
        if let Some(s) = self.socket.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}
impl Drop for SocketIo {
    fn drop(&mut self) {
        self.close()
    }
}
