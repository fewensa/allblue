use crate::{
    boundary::{input, invalid},
    net::{required, text},
    net_abi::*,
};
use allblue_core::{Channel, Result};
use allblue_net::*;
use std::time::Duration;

pub(crate) unsafe fn binding(
    p: *const allblue_network_binding_t,
) -> Result<Option<NetworkBinding>> {
    // SAFETY: every non-null binding and its strings are borrowed for this call.
    unsafe {
        let Some(b) = p.as_ref() else { return Ok(None) };
        Ok(Some(NetworkBinding {
            interface_name: text(b.interface_name)?,
            interface_index: (b.interface_index != 0).then_some(b.interface_index),
            local_ip: text(b.local_ip)?
                .map(|ip| ip.parse().map_err(|_| invalid("Invalid local IP")))
                .transpose()?,
            android_network_handle: (b.network_handle != 0).then_some(b.network_handle),
        }))
    }
}
unsafe fn wifi(ptr: *const allblue_wifi_config_t) -> Result<Option<WifiHotspotConfig>> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: the caller keeps the versioned config and its fields live for this call.
    unsafe { crate::wifi::config(crate::boundary::versioned(ptr)?).map(Some) }
}
pub(crate) unsafe fn tcp_endpoint(o: allblue_tcp_endpoint_t) -> Result<TcpEndpoint> {
    // SAFETY: caller retains all option strings and the binding for open.
    let mut ep = unsafe { TcpEndpoint::new(required(o.host)?, o.port) };
    // SAFETY: optional binding has the same lifetime as the endpoint.
    ep.bind = unsafe { binding(o.bind) }?;
    // SAFETY: wifi has the same lifetime as the binding.
    ep.wifi = unsafe { wifi(o.wifi) }?;
    ep.nodelay = o.enable_nagle == 0;
    if o.connect_timeout_ms != 0 {
        ep.connect_timeout = Duration::from_millis(o.connect_timeout_ms.into())
    }
    if o.disable_keepalive != 0 {
        ep.keepalive = None
    } else if let Some(k) = &mut ep.keepalive {
        if o.keepalive_idle_secs != 0 {
            k.idle = Duration::from_secs(o.keepalive_idle_secs.into())
        }
        if o.keepalive_interval_secs != 0 {
            k.interval = Duration::from_secs(o.keepalive_interval_secs.into())
        }
        if o.keepalive_retries != 0 {
            k.retries = o.keepalive_retries
        }
    }
    ep.overflow_policy = crate::boundary::overflow(o.overflow_policy)?;
    ep.read_buffer_capacity = (o.read_buffer_capacity != 0).then_some(o.read_buffer_capacity);
    ep.recv_buffer_size = (o.recv_buffer_size > 0).then_some(o.recv_buffer_size);
    ep.send_buffer_size = (o.send_buffer_size > 0).then_some(o.send_buffer_size);
    Ok(ep)
}
pub(super) unsafe fn tcp(o: allblue_tcp_endpoint_t) -> Result<Channel> {
    // SAFETY: endpoint data is borrowed only while parsing.
    TcpChannelDriver::open(unsafe { tcp_endpoint(o)? }, Default::default())
}
pub(crate) unsafe fn udp_endpoint(o: allblue_udp_endpoint_t) -> Result<UdpEndpoint> {
    // SAFETY: caller retains all referenced bindings and strings until open returns.
    let (mut ep, bind, group) = unsafe {
        (
            UdpEndpoint::new(text(o.remote_host)?.unwrap_or_default(), o.remote_port),
            binding(o.bind)?,
            text(o.multicast_group)?,
        )
    };
    ep.bind = bind;
    // SAFETY: wifi has the same lifetime as the binding.
    ep.wifi = unsafe { wifi(o.wifi) }?;
    ep.broadcast = o.broadcast != 0;
    ep.local_port = Some(o.local_port);
    ep.multicast_group = group;
    if o.max_datagram_size != 0 {
        ep.max_datagram_size = o.max_datagram_size
    }
    Ok(ep)
}
pub(super) unsafe fn udp(o: allblue_udp_endpoint_t) -> Result<Channel> {
    // SAFETY: endpoint data is borrowed only while parsing.
    UdpChannelDriver::open(unsafe { udp_endpoint(o)? }, Default::default())
}
unsafe fn array<'a, T>(p: *const T, n: usize) -> Result<&'a [T]> {
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() || n > (isize::MAX as usize) / size_of::<T>() {
        return Err(invalid("Invalid array"));
    }
    // SAFETY: caller supplies n initialized elements, and the byte count fits isize.
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}
pub(super) unsafe fn discovery(o: allblue_net_discovery_options_t) -> Result<NetDiscoveryConfig> {
    // SAFETY: caller supplies immutable arrays and strings for this invocation; copy before returning.
    unsafe {
        let mut cfg = NetDiscoveryConfig {
            stop_udp_on_first_match: o.stop_udp_on_first_match != 0,
            deduplicate_responses: o.repeat_responses == 0,
            bind: binding(o.bind)?,
            mdns_destination: text(o.mdns_destination)?
                .map(|s| s.parse().map_err(|_| invalid("Invalid DNS destination")))
                .transpose()?,
            ..Default::default()
        };
        for s in array(o.mdns_service_types, o.mdns_service_count)? {
            cfg.mdns_service_types.push(required(*s)?)
        }
        for c in array(o.tcp_candidates, o.tcp_candidate_count)? {
            cfg.tcp_candidates.push((required(c.host)?, c.port))
        }
        let schedules = if o.udp_schedules.is_null() {
            &[][..]
        } else {
            array(o.udp_schedules, o.udp_probe_count)?
        };
        for (index, p) in array(o.udp_probes, o.udp_probe_count)?.iter().enumerate() {
            let schedule = schedules.get(index).copied().unwrap_or_default();
            let target = match p.target {
                0 => UdpProbeTarget::SubnetBroadcast,
                1 => UdpProbeTarget::GlobalBroadcast,
                2 => UdpProbeTarget::Multicast(required(p.host)?),
                3 => UdpProbeTarget::Unicast(required(p.host)?),
                4 => UdpProbeTarget::DirectedBroadcast(required(p.host)?),
                5 => UdpProbeTarget::HostSweep {
                    cidr: required(p.host)?,
                    max_hosts: schedule.max_hosts,
                },
                _ => return Err(invalid("Unknown UDP probe target")),
            };
            cfg.udp_probes.push(UdpProbeSpec {
                target,
                port: p.port,
                response_port: (p.response_port != 0).then_some(p.response_port),
                start_after: Duration::from_millis(schedule.start_after_ms.into()),
                interval: Duration::from_millis(p.interval_ms.into()),
                payload: input(p.payload, p.payload_len)?.to_vec(),
            });
        }
        Ok(cfg)
    }
}
