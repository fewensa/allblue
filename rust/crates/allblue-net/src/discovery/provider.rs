use super::{interfaces, mdns, tcp_probe, udp_probe};
use crate::{socket_sys::error, NetDetail, NetDiscoveryConfig, NetProtocol, NetworkBinding};
use allblue_core::{
    ALLBlueDevice, DeviceDetail, DiscoveryBackend, DiscoverySink, Result, Transport,
};
use std::{
    collections::HashSet,
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

type Sighting = (NetProtocol, String, u16, Option<u32>, Option<String>);

pub(super) struct Scan {
    stopped: AtomicBool,
    sink: Arc<dyn DiscoverySink>,
    seen: Mutex<HashSet<Sighting>>,
}
impl Scan {
    pub(super) fn running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
    pub(super) fn emit(&self, n: NetDetail) {
        let fresh = self.seen.lock().unwrap_or_else(|p| p.into_inner()).insert((
            n.protocol,
            n.host.clone(),
            n.port,
            n.interface_index,
            n.service_type.clone(),
        ));
        if fresh && self.running() {
            self.sink.push_device(ALLBlueDevice {
                id: format!("{:?}://{}:{}", n.protocol, n.host, n.port),
                name: n.hostname.clone(),
                transport: Transport::Net,
                detail: DeviceDetail::Net(n),
            });
        }
    }
}
pub(super) fn detail(peer: SocketAddr, protocol: NetProtocol, b: &NetworkBinding) -> NetDetail {
    NetDetail {
        host: peer.ip().to_string(),
        port: peer.port(),
        protocol,
        interface_index: b.interface_index,
        interface_name: b.interface_name.clone(),
        network_handle: b.android_network_handle,
        hostname: None,
        service_type: None,
        txt_records: Vec::new(),
        raw_probe_response: Vec::new(),
    }
}
pub struct NetDiscoveryProvider(Arc<Scan>);
impl NetDiscoveryProvider {
    pub fn start(
        cfg: NetDiscoveryConfig,
        sink: Arc<dyn DiscoverySink>,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        let scan = Arc::new(Scan {
            sink,
            stopped: AtomicBool::new(false),
            seen: Mutex::default(),
        });
        let session = Self(scan.clone());
        if cfg.udp_probes.is_empty()
            && cfg.mdns_service_types.is_empty()
            && cfg.tcp_candidates.is_empty()
        {
            return Ok(Box::new(session));
        }
        let mut links = interfaces::active().map_err(error)?;
        let explicit = cfg.bind.as_ref();
        links.retain(|link| match explicit {
            Some(b) => link.matches(b),
            None => link.binding.local_ip.is_some_and(|ip| !ip.is_loopback()),
        });
        if let Some(b) = explicit {
            for link in &mut links {
                link.binding.android_network_handle = b.android_network_handle;
            }
        }
        if links.is_empty() {
            return Err(error(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "No matching active LAN interface",
            )));
        }
        #[cfg(target_os = "android")]
        let locks = crate::hotspot::android::locks(
            !cfg.mdns_service_types.is_empty() || !cfg.udp_probes.is_empty(),
        )?;
        let mut probes = udp_probe::prepare(&cfg, &links).map_err(error)?;
        let mut dns = mdns::prepare(&cfg, &links).map_err(error)?;
        tcp_probe::start(cfg.tcp_candidates, links, scan.clone()).map_err(error)?;
        if !probes.is_empty() || !dns.is_empty() {
            std::thread::Builder::new()
                .spawn(move || {
                    #[cfg(target_os = "android")]
                    let _locks = locks;
                    while scan.running() {
                        let result = probes
                            .iter_mut()
                            .try_for_each(|p| p.step(&scan))
                            .and_then(|()| dns.iter_mut().try_for_each(|m| m.step(&scan)));
                        if let Err(e) = result {
                            scan.sink.report_error(error(e));
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                })
                .map_err(error)?;
        }
        Ok(Box::new(session))
    }
}
impl DiscoveryBackend for NetDiscoveryProvider {
    fn stop(&self) {
        self.0.stopped.store(true, Ordering::Release)
    }
}
impl Drop for NetDiscoveryProvider {
    fn drop(&mut self) {
        self.stop()
    }
}
