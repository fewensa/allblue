#[cfg(target_os = "ios")]
use super::bonjour as mdns;
#[cfg(not(target_os = "ios"))]
use super::mdns;
use super::{interfaces, tcp_probe, udp_probe};
use crate::{socket_sys::error, NetDetail, NetDiscoveryConfig, NetProtocol, NetworkBinding};
use allblue_core::{
    ALLBlueDevice, DeviceDetail, DiscoveryBackend, DiscoverySink, Error, Result, Transport,
};
use std::{
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// Receives resolved network metadata directly, including binary probe and TXT values.
pub trait NetDiscoverySink: Send + Sync {
    fn complete(&self) {}
    fn found(&self, detail: NetDetail);
    fn report_error(&self, error: Error);
}
struct DeviceSink(Arc<dyn DiscoverySink>);
impl NetDiscoverySink for DeviceSink {
    fn complete(&self) {
        self.0.complete();
    }
    fn found(&self, n: NetDetail) {
        let protocol = match n.protocol {
            NetProtocol::Tcp => "tcp",
            NetProtocol::Udp => "udp",
        };
        self.0.push_device(ALLBlueDevice {
            id: format!("{protocol}://{}:{}", n.host, n.port),
            name: n
                .service_instance_name
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| n.hostname.clone()),
            transport: Transport::Net,
            detail: DeviceDetail::Net(n),
        });
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}

type Sighting = (
    i32,
    String,
    u16,
    Option<u32>,
    Option<String>,
    Option<String>,
    Vec<u8>,
);

pub(super) struct Scan {
    stopped: AtomicBool,
    activity: Mutex<Option<allblue_core::DiscoveryLease>>,
    sink: Arc<dyn NetDiscoverySink>,
    deduplicate_responses: bool,
    seen: Mutex<Vec<Sighting>>,
}
impl Scan {
    fn stop(&self) -> bool {
        let first = !self.stopped.swap(true, Ordering::AcqRel);
        let lease = self
            .activity
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        drop(lease);
        first
    }
    pub(super) fn complete(&self) {
        if self.stop() {
            self.sink.complete();
        }
    }
    pub(super) fn running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
    pub(super) fn emit(&self, n: NetDetail) {
        if n.protocol != NetProtocol::Udp || n.service_type.is_some() || self.deduplicate_responses
        {
            let key = (
                n.protocol as i32,
                n.host.clone(),
                n.port,
                n.interface_index,
                n.service_type.clone(),
                n.service_instance_name.clone(),
                n.raw_probe_response.clone(),
            );
            {
                let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
                match seen.binary_search(&key) {
                    Ok(_) => return,
                    Err(i) => seen.insert(i, key),
                }
            }
        }
        if self.running() {
            self.sink.found(n);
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
        service_instance_name: None,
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
        Self::start_details(cfg, Arc::new(DeviceSink(sink)))
    }
    pub fn start_details(
        cfg: NetDiscoveryConfig,
        sink: Arc<dyn NetDiscoverySink>,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        let scan = Arc::new(Scan {
            sink,
            stopped: AtomicBool::new(false),
            activity: Mutex::default(),
            seen: Mutex::default(),
            deduplicate_responses: cfg.deduplicate_responses,
        });
        let session = Self(scan.clone());
        if cfg.udp_probes.is_empty()
            && cfg.mdns_service_types.is_empty()
            && cfg.tcp_candidates.is_empty()
        {
            scan.complete();
            return Ok(Box::new(session));
        }
        // An unbound system Bonjour browse lets mDNSResponder select interfaces as
        // they appear, including when a user grants Local Network access mid-browse.
        let system_selects_links = cfg!(target_os = "ios")
            && cfg.bind.is_none()
            && cfg.udp_probes.is_empty()
            && cfg.tcp_candidates.is_empty();
        let mut links = if system_selects_links {
            Vec::new()
        } else {
            interfaces::active().map_err(error)?
        };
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
        if links.is_empty() && !system_selects_links {
            return Err(error(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "No matching active LAN interface",
            )));
        }
        #[cfg(target_os = "android")]
        let locks = crate::hotspot::android::locks(
            (!cfg.mdns_service_types.is_empty()
                && cfg
                    .mdns_destination
                    .is_none_or(|addr| addr.ip().is_multicast()))
                || cfg
                    .udp_probes
                    .iter()
                    .any(|probe| !matches!(probe.target, crate::UdpProbeTarget::Unicast(_))),
        )?;
        let mut probes = udp_probe::prepare(&cfg, &links).map_err(error)?;
        let mut dns = mdns::prepare(&cfg, &links).map_err(error)?;
        let finite = probes.is_empty() && dns.is_empty();
        let lease = allblue_core::DiscoveryLease::begin(Transport::Net);
        *scan.activity.lock().unwrap_or_else(|p| p.into_inner()) = Some(lease);
        tcp_probe::start(cfg.tcp_candidates, links, scan.clone(), finite).map_err(error)?;
        if !probes.is_empty() || !dns.is_empty() {
            allblue_core::spawn_worker(
                None,
                Box::new(move || {
                    #[cfg(target_os = "android")]
                    let _locks = locks;
                    while scan.running() {
                        let result = probes
                            .iter_mut()
                            .try_for_each(|p| p.step(&scan))
                            .and_then(|()| dns.iter_mut().try_for_each(|m| m.step(&scan)));
                        if let Err(e) = result {
                            if scan.stop() {
                                scan.sink.report_error(error(e));
                            }
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }),
            )
            .map_err(error)?;
        }
        Ok(Box::new(session))
    }
}
impl DiscoveryBackend for NetDiscoveryProvider {
    fn stop(&self) {
        self.0.stop();
    }
}
impl Drop for NetDiscoveryProvider {
    fn drop(&mut self) {
        self.stop()
    }
}
