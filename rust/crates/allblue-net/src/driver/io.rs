use crate::socket_sys::{error, poll};
use allblue_core::{DisconnectKind, DisconnectReason, Error, InboundSink, Result};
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
    hotspot: Mutex<Option<Arc<crate::HotspotLease>>>,
}
impl SocketIo {
    pub(super) fn start(
        s: Socket,
        sink: Arc<dyn InboundSink>,
        datagram: bool,
        destination: Option<SocketAddr>,
        hotspot: Option<Arc<crate::HotspotLease>>,
    ) -> Result<Self> {
        if let Some(lease) = &hotspot {
            let sink = sink.clone();
            lease.on_lost(move || {
                sink.disconnect(DisconnectReason::new(DisconnectKind::NetworkLost))
            })?;
        }
        let socket = Arc::new(s);
        let reader = socket.clone();
        let udp = if datagram {
            Some(std::net::UdpSocket::from(
                socket.try_clone().map_err(error)?,
            ))
        } else {
            None
        };
        let state = Arc::new(State {
            closed: AtomicBool::new(false),
            wait_write: AtomicBool::new(false),
        });
        let worker = state.clone();
        allblue_core::spawn_worker(
            None,
            Box::new(move || {
                // Receive even datagrams above the preferred transmit MTU intact.
                let mut buf = vec![0; if datagram { 65535 } else { 16384 }];
                let failure = loop {
                    if worker.closed.load(Ordering::Acquire) {
                        break None;
                    }
                    let events = match poll(
                        &reader,
                        true,
                        worker.wait_write.load(Ordering::Acquire),
                        Duration::from_millis(25),
                    ) {
                        Ok(e) => e,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => break Some(e),
                    };
                    if worker.closed.load(Ordering::Acquire) {
                        break None;
                    }
                    if events.write && worker.wait_write.swap(false, Ordering::AcqRel) {
                        sink.notify_write_ready()
                    }
                    if events.read || events.failed {
                        let read = if let Some(udp) = &udp {
                            udp.recv_from(&mut buf).map(|(n, addr)| (n, Some(addr)))
                        } else {
                            (&*reader).read(&mut buf).map(|n| (n, None))
                        };
                        match read {
                            Ok((0, None)) => {
                                sink.disconnect(DisconnectReason::new(DisconnectKind::PeerClosed));
                                return;
                            }
                            Ok((n, remote)) => {
                                if let Some(addr) = remote {
                                    sink.push_datagram(&buf[..n], addr);
                                } else {
                                    sink.push_data(&buf[..n]);
                                }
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
                            Err(e) => break Some(e),
                        }
                    }
                };
                if let Some(e) = failure {
                    if !worker.closed.load(Ordering::Acquire) {
                        sink.report_terminal_error(error(e));
                    }
                }
            }),
        )
        .map_err(error)?;
        Ok(Self {
            socket: Mutex::new(Some(socket)),
            state,
            destination,
            hotspot: Mutex::new(hotspot),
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
        self.write_tracked(data, None, &|| {})
    }
    pub(super) fn write_tracked(
        &self,
        data: &[u8],
        cancellation: Option<&allblue_core::WriteCancellation>,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        let s = self.socket()?;
        loop {
            if let Some(cancellation) = cancellation {
                cancellation.check()?;
            }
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
                Ok(n) => {
                    if n == data.len() {
                        submitted();
                    }
                    return Ok(n);
                }
                Err(e) => return Err(error(e)),
            }
        }
    }
    pub(super) fn close(&self) {
        self.state.closed.store(true, Ordering::Release);
        if let Some(s) = self.socket.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        let lease = self
            .hotspot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(lease);
    }
}
impl Drop for SocketIo {
    fn drop(&mut self) {
        self.close()
    }
}
