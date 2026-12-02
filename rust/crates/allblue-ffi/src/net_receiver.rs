use crate::{
    boundary::{invalid, Context},
    callback::Callbacks,
    discovery::Discoverer,
    net_abi::*,
};
use allblue_core::{ALLBlueDevice, DeviceDetail, DiscoverySink, Error, Result};
use allblue_net::{NetDiscoveryConfig, NetDiscoveryProvider};
use std::{
    ffi::{c_char, c_void, CString},
    ptr,
    sync::Arc,
};
struct Receiver {
    ctx: Context,
    notify: extern "C" fn(*const allblue_net_detail_t, *mut c_void),
    calls: Arc<Callbacks>,
}
fn optional(s: Option<&str>) -> Option<CString> {
    s.and_then(|v| CString::new(v).ok())
}
fn raw(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}
impl DiscoverySink for Receiver {
    fn report_error(&self, _: Error) {
        self.calls.stop()
    }
    fn push_device(&self, d: ALLBlueDevice) {
        let DeviceDetail::Net(n) = d.detail else {
            return;
        };
        let Some(_call) = self.calls.enter() else {
            return;
        };
        let Ok(host) = CString::new(n.host) else {
            return;
        };
        let name = optional(n.interface_name.as_deref());
        let service = optional(n.service_type.as_deref());
        let hostname = optional(n.hostname.as_deref());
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
        (self.notify)(&detail, self.ctx.ptr());
    }
}
pub(super) fn start(
    cfg: NetDiscoveryConfig,
    cb: allblue_net_device_fn,
    ctx: Context,
) -> Result<Discoverer> {
    let calls = Arc::new(Callbacks::default());
    let r = Receiver {
        notify: cb.ok_or_else(|| invalid("Missing network callback"))?,
        ctx,
        calls: calls.clone(),
    };
    let backend = NetDiscoveryProvider::start(cfg, Arc::new(r)).inspect_err(|_| calls.stop())?;
    Ok(Discoverer { calls, backend })
}
