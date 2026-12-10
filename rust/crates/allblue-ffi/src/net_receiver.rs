use crate::{
    boundary::{invalid, Context},
    callback::Callbacks,
    discovery::Discoverer,
    net_abi::*,
};
use allblue_core::{Error, Result};
use allblue_net::{NetDetail, NetDiscoveryConfig, NetDiscoveryProvider, NetDiscoverySink};
use std::{
    ffi::{c_char, c_void, CString},
    ptr,
    sync::Arc,
};
#[repr(C)]
struct ResolvedDetail {
    detail: allblue_net_detail_t,
    instance: *const c_char,
}

struct Receiver {
    ctx: Context,
    notify: extern "C" fn(*const allblue_net_detail_t, *mut c_void),
    calls: Arc<Callbacks>,
    filter: allblue_net_filter_fn,
    on_finished: allblue_net_finished_fn,
    deferred: bool,
}
fn optional(s: Option<&str>) -> Option<CString> {
    s.and_then(|v| CString::new(v).ok())
}
fn raw(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}
impl Receiver {
    fn finish(&self, err: Option<Error>) {
        if let Some(_call) = self.calls.enter() {
            if let Some(done) = self.on_finished {
                let message = optional(err.as_ref().map(Error::message));
                done(
                    err.as_ref().map_or(0, |e| e.code() as i32),
                    raw(&message),
                    self.ctx.ptr(),
                );
            }
        }
        self.calls.stop();
    }
}
impl NetDiscoverySink for Receiver {
    fn complete(&self) {
        self.finish(None);
    }
    fn report_error(&self, err: Error) {
        self.finish(Some(err));
    }
    fn found(&self, n: NetDetail) {
        self.offer(n);
    }
    fn offer(&self, n: NetDetail) -> bool {
        let Some(_call) = self.calls.enter() else {
            return false;
        };
        let Ok(host) = CString::new(n.host) else {
            return false;
        };
        let name = optional(n.interface_name.as_deref());
        let service = optional(n.service_type.as_deref());
        let hostname = optional(n.hostname.as_deref());
        if (n.interface_name.is_some() && name.is_none())
            || (n.service_type.is_some() && service.is_none())
            || (n.hostname.is_some() && hostname.is_none())
        {
            return false;
        }
        let instance = optional(
            n.service_instance_name
                .as_deref()
                .and_then(allblue_core::device_text),
        );
        let keys: Vec<_> = n
            .txt_records
            .iter()
            .map(|(k, _)| optional(Some(k)))
            .collect();
        let txt: Vec<_> = keys
            .iter()
            .zip(&n.txt_records)
            .filter_map(|(k, (_, v))| {
                Some(allblue_txt_record_t {
                    key: k.as_ref()?.as_ptr(),
                    value: v.as_ptr(),
                    length: v.len(),
                })
            })
            .collect();
        let detail = allblue_net_detail_t {
            host: host.as_ptr(),
            port: n.port,
            protocol: n.protocol as i32,
            bind: allblue_network_binding_t {
                interface_name: raw(&name),
                interface_index: n.interface_index.unwrap_or(0),
                local_ip: ptr::null(),
                network_handle: n.network_handle.unwrap_or(0),
            },
            hostname: raw(&hostname),
            service_type: raw(&service),
            txt_records: txt.as_ptr(),
            txt_count: txt.len(),
            raw_probe_response: n.raw_probe_response.as_ptr(),
            raw_probe_length: n.raw_probe_response.len(),
        };
        let resolved = ResolvedDetail {
            detail,
            instance: raw(&instance),
        };
        let detail = std::ptr::from_ref(&resolved).cast();
        if self
            .filter
            .is_some_and(|filter| filter(detail, self.ctx.ptr()) == 0)
        {
            return false;
        }
        // The filter may have stopped this scan and released its context reentrantly.
        let Some(_notify) = self.calls.enter() else {
            return false;
        };
        (self.notify)(detail, self.ctx.ptr());
        !self.deferred
    }
}
pub(super) unsafe fn instance(detail: *const allblue_net_detail_t) -> *const c_char {
    // SAFETY: the network callback receives the first field of a live ResolvedDetail.
    unsafe { detail.cast::<ResolvedDetail>().as_ref() }.map_or(ptr::null(), |d| d.instance)
}

pub(super) fn start(
    cfg: NetDiscoveryConfig,
    cb: allblue_net_device_fn,
    ctx: Context,
    opts: &allblue_net_discovery_options_t,
) -> Result<Discoverer> {
    let calls = Arc::new(Callbacks::default());
    let r = Receiver {
        notify: cb.ok_or_else(|| invalid("Missing network callback"))?,
        ctx,
        calls: calls.clone(),
        filter: opts.filter,
        on_finished: opts.on_finished,
        deferred: opts.defer_udp_match != 0,
    };
    let ack = allblue_net::UdpMatch::default();
    let udp_match = (cfg.stop_udp_on_first_match && r.deferred).then(|| ack.clone());
    let backend = NetDiscoveryProvider::start_controlled(cfg, Arc::new(r), ack)
        .inspect_err(|_| calls.stop())?;
    Ok(Discoverer {
        calls,
        backend,
        udp_match,
    })
}
