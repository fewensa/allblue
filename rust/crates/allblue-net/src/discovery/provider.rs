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
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// Receives resolved network metadata directly, including binary probe and TXT values.
pub trait NetDiscoverySink: Send + Sync {
    fn complete(&self) {}
    fn found(&self, detail: NetDetail);
    /// Return true only when this observation passed the consumer filter.
    fn offer(&self, detail: NetDetail) -> bool {
        self.found(detail);
        true
    }
    fn report_error(&self, error: Error);
}
pub type NetDeviceFilter = Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>;
struct DeviceSink(Arc<dyn DiscoverySink>, Option<NetDeviceFilter>);

/// Acknowledgement from an async SDK after its public filter accepted a UDP probe response.
#[derive(Clone, Default)]
pub struct UdpMatch(Arc<AtomicBool>);
impl UdpMatch {
    pub fn accept(&self) {
        self.0.store(true, Ordering::Release);
    }
}

impl NetDiscoverySink for DeviceSink {
    fn complete(&self) {
        self.0.complete();
    }
    fn found(&self, n: NetDetail) {
        self.offer(n);
    }
    fn offer(&self, n: NetDetail) -> bool {
        let protocol = match n.protocol {
            NetProtocol::Tcp => "tcp",
            NetProtocol::Udp => "udp",
        };
        let device = ALLBlueDevice {
            id: format!("{protocol}://{}:{}", n.host, n.port),
            name: n
                .service_instance_name
                .clone()
                .and_then(allblue_core::sanitize_device_text)
                .or_else(|| {
                    n.hostname
                        .clone()
                        .and_then(allblue_core::sanitize_device_text)
                }),
            transport: Transport::Net,
            detail: DeviceDetail::Net(n),
        };
        if self.1.as_ref().is_some_and(|filter| !filter(&device)) {
            return false;
        }
        self.0.push_device(device);
        true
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
    udp_match: Option<UdpMatch>,
    sources: AtomicUsize,
    activity: Mutex<Option<allblue_core::DiscoveryLease>>,
    sink: Arc<dyn NetDiscoverySink>,
    deduplicate_responses: bool,
    seen: Mutex<Vec<Sighting>>,
}
impl Scan {
    #[cfg(test)]
    pub(super) fn test_scan(sink: Arc<dyn NetDiscoverySink>) -> Arc<Self> {
        Arc::new(Self {
            stopped: AtomicBool::new(false),
            udp_match: None,
            sources: AtomicUsize::new(1),
            activity: Mutex::default(),
            sink,
            deduplicate_responses: false,
            seen: Mutex::default(),
        })
    }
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
    pub(super) fn fail(&self, cause: std::io::Error) {
        if self.stop() {
            self.sink.report_error(error(cause));
        }
    }

    pub(super) fn source_done(&self) {
        if self.sources.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.complete();
        }
    }
    pub(super) fn udp_running(&self) -> bool {
        self.running()
            && !self
                .udp_match
                .as_ref()
                .is_some_and(|m| m.0.load(Ordering::Acquire))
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
            let probe = n.protocol == NetProtocol::Udp && n.service_type.is_none();
            if self.sink.offer(n) && probe {
                if let Some(ack) = &self.udp_match {
                    ack.accept();
                }
            }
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
        Self::start_filtered(cfg, sink, None)
    }
    pub fn start_filtered(
        cfg: NetDiscoveryConfig,
        sink: Arc<dyn DiscoverySink>,
        filter: Option<NetDeviceFilter>,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        Self::start_details(cfg, Arc::new(DeviceSink(sink, filter)))
    }
    pub fn start_details(
        cfg: NetDiscoveryConfig,
        sink: Arc<dyn NetDiscoverySink>,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        Self::start_controlled(cfg, sink, UdpMatch::default())
    }
    pub fn start_controlled(
        cfg: NetDiscoveryConfig,
        sink: Arc<dyn NetDiscoverySink>,
        ack: UdpMatch,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        let scan = Arc::new(Scan {
            udp_match: cfg.stop_udp_on_first_match.then_some(ack),
            sources: AtomicUsize::new(0),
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
        #[cfg(target_os = "android")]
        {
            if !cfg.mdns_service_types.is_empty() {
                crate::socket_sys::require_android_lan(
                    cfg.mdns_destination.map(|addr| addr.ip()),
                    cfg.bind.as_ref(),
                )
                .map_err(error)?;
            }
            if cfg
                .udp_probes
                .iter()
                .any(|probe| probe.target.needs_multicast_reception())
            {
                crate::socket_sys::require_android_lan(None, cfg.bind.as_ref()).map_err(error)?;
            }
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
        if links.is_empty() && !system_selects_links {
            return Err(error(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "No matching active LAN interface",
            )));
        }
        #[cfg(target_os = "android")]
        let dns_locks = crate::hotspot::android::locks(
            !cfg.mdns_service_types.is_empty()
                && cfg.mdns_destination.is_none_or(|a| a.ip().is_multicast()),
        )?;
        #[cfg(target_os = "android")]
        let udp_locks = crate::hotspot::android::locks(
            cfg.udp_probes
                .iter()
                .any(|probe| probe.target.needs_multicast_reception()),
        )?;
        let mut probes = udp_probe::prepare(&cfg, &links).map_err(error)?;
        let mut dns = mdns::prepare(&cfg, &links).map_err(error)?;
        let io = !probes.is_empty() || !dns.is_empty();
        let sources = usize::from(io) + usize::from(!cfg.tcp_candidates.is_empty());
        if sources == 0 {
            scan.complete();
            return Ok(Box::new(session));
        }
        scan.sources.store(sources, Ordering::Release);
        let lease = allblue_core::DiscoveryLease::begin(Transport::Net);
        *scan.activity.lock().unwrap_or_else(|p| p.into_inner()) = Some(lease);
        tcp_probe::start(cfg.tcp_candidates, links, scan.clone()).map_err(error)?;
        if io {
            allblue_core::spawn_worker(
                None,
                Box::new(move || {
                    #[cfg(target_os = "android")]
                    let _dns_locks = dns_locks;
                    #[cfg(target_os = "android")]
                    let mut udp_locks = Some(udp_locks);
                    while scan.running() {
                        let result = udp_probe::step_all(&mut probes, &scan)
                            .and_then(|()| dns.iter_mut().try_for_each(|m| m.step(&scan)));
                        if let Err(e) = result {
                            scan.fail(e);
                            return;
                        }
                        if scan.udp_running() {
                            probes.retain(|probe| probe.active());
                        } else {
                            probes.clear();
                        }
                        if probes.is_empty() {
                            #[cfg(target_os = "android")]
                            drop(udp_locks.take());
                            if dns.is_empty() {
                                scan.source_done();
                                return;
                            }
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
