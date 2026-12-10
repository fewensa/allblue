use super::*;
#[cfg(feature = "net")]
use crate::net_abi::*;
use std::any::Any;
use std::ffi::{c_char, CStr, CString};

/// Each allocation has a stable address, independent of moves of the outer result.
#[derive(Default)]
struct Storage(Vec<Box<dyn Any>>);
impl Storage {
    fn keep<T: 'static>(&mut self, value: T) -> *const T {
        let value = Box::new(value);
        let address = ptr::from_ref(&*value);
        self.0.push(value);
        address
    }
    fn text(&mut self, text: &str) -> Result<*const c_char> {
        let text = CString::new(text).map_err(|_| invalid("NUL in resolved device identity"))?;
        let p = text.as_ptr();
        self.0.push(Box::new(text));
        Ok(p)
    }
    unsafe fn string(&mut self, field: &mut *const c_char) {
        if !field.is_null() {
            // SAFETY: the enclosing descriptor guarantees a terminated string through this copy.
            let owned = unsafe { CStr::from_ptr(*field) }.to_owned();
            *field = owned.as_ptr();
            self.0.push(Box::new(owned));
        }
    }
    #[cfg(feature = "net")]
    unsafe fn binding(
        &mut self,
        p: *const allblue_network_binding_t,
    ) -> *const allblue_network_binding_t {
        // SAFETY: a non-null binding and its strings are borrowed with its endpoint.
        unsafe {
            let Some(mut binding) = p.as_ref().copied() else {
                return ptr::null();
            };
            self.string(&mut binding.interface_name);
            self.string(&mut binding.local_ip);
            self.keep(binding)
        }
    }
    #[cfg(feature = "net")]
    unsafe fn wifi(
        &mut self,
        p: *const allblue_wifi_config_t,
    ) -> Result<*const allblue_wifi_config_t> {
        if p.is_null() {
            return Ok(ptr::null());
        }
        // SAFETY: the source endpoint owns its config, token and strings until this copy returns.
        unsafe {
            let mut cfg = versioned(p)?;
            self.string(&mut cfg.ssid);
            self.string(&mut cfg.passphrase);
            if let Some(token) = cfg.cancellation.as_ref() {
                cfg.cancellation = self.keep(token.clone());
            }
            cfg.struct_size = size_of_val(&cfg) as u32;
            Ok(self.keep(cfg))
        }
    }

    #[cfg(all(any(feature = "usb", feature = "serial"), not(target_os = "ios")))]
    fn retain_fd(&mut self, fd: &mut i32) -> Result<()> {
        if *fd < 0 {
            return Ok(());
        }
        #[cfg(any(
            target_os = "android",
            all(target_os = "linux", not(target_env = "ohos"))
        ))]
        {
            #[cfg(not(feature = "usb"))]
            use allblue_serial::duplicate_descriptor;
            #[cfg(feature = "usb")]
            use allblue_usb::backend::android_fd::duplicate_descriptor;
            use std::os::fd::AsRawFd;
            let file = duplicate_descriptor(*fd)?;
            *fd = file.as_raw_fd();
            self.keep(file);
            Ok(())
        }
        #[cfg(not(any(
            target_os = "android",
            all(target_os = "linux", not(target_env = "ohos"))
        )))]
        Err(Error::new(
            ErrorCode::Unsupported,
            "Android file descriptors are not supported on this OS",
        ))
    }
    #[cfg(feature = "ble")]
    unsafe fn ble(&mut self, p: *const c_void, id: &str) -> Result<*const c_void> {
        // SAFETY: parse() already validated the versioned BLE options and list length.
        unsafe {
            let mut opts: allblue_ble_open_opts_t = versioned(p.cast())?;
            opts.struct_size = size_of_val(&opts) as u32;
            opts.device_id = self.text(id)?;
            for field in [
                &mut opts.service_uuid,
                &mut opts.write_uuid,
                &mut opts.notify_uuid,
                &mut opts.flow_uuid,
            ] {
                self.string(field);
            }
            if !opts.custom_flow.is_null() {
                let mut flow = versioned(opts.custom_flow)?;
                flow.struct_size = size_of_val(&flow) as u32;
                opts.custom_flow = self.keep(flow);
            }
            if opts.profile_candidate_count != 0 {
                let mut candidates = std::slice::from_raw_parts(
                    opts.profile_candidates,
                    opts.profile_candidate_count,
                )
                .to_vec();
                for candidate in &mut candidates {
                    for selector in [
                        &mut candidate.service,
                        &mut candidate.write,
                        &mut candidate.notify,
                        &mut candidate.flow,
                    ] {
                        self.string(&mut selector.value);
                    }
                }
                opts.profile_candidates = candidates.as_ptr();
                self.0.push(Box::new(candidates));
            } else {
                opts.profile_candidates = ptr::null();
            }
            Ok(self.keep(opts).cast())
        }
    }
}

pub(super) struct OwnedEndpoint {
    pub(super) descriptor: allblue_endpoint_t,
    _storage: Storage,
}

impl OwnedEndpoint {
    pub(super) unsafe fn copy(ep: allblue_endpoint_t, target: Endpoint) -> Result<Self> {
        let mut storage = Storage::default();
        // SAFETY: this is called only after tag/type validation in parse(). Copy all
        // variable-length input while the caller owns it; replace IDs from the resolved target.
        #[allow(unused_unsafe, unused_variables, unused_mut, unreachable_code)]
        let options: *const c_void = unsafe {
            match target {
                #[cfg(feature = "ble")]
                Endpoint::Ble(e) => storage.ble(ep.options, &e.device_id)?,
                #[cfg(feature = "classic")]
                Endpoint::Classic(e) => {
                    let mut o: allblue_classic_open_opts_t = versioned(ep.options.cast())?;
                    o.struct_size = size_of_val(&o) as u32;
                    o.device_id = storage.text(&e.device_id)?;
                    o.mfi_protocol = e
                        .mfi_protocol
                        .as_deref()
                        .map(|s| storage.text(s))
                        .transpose()?
                        .unwrap_or(ptr::null());
                    storage.string(&mut o.spp_uuid);
                    storage.keep(o).cast()
                }
                #[cfg(all(feature = "usb", target_os = "ios"))]
                Endpoint::Usb(_) => return Err(unavailable_transport(Transport::Usb)),
                #[cfg(all(feature = "usb", not(target_os = "ios")))]
                Endpoint::Usb(e) => {
                    let mut o: allblue_usb_open_opts_t = versioned(ep.options.cast())?;
                    o.struct_size = size_of_val(&o) as u32;
                    o.device_id = e
                        .device_id
                        .as_deref()
                        .map(|s| storage.text(s))
                        .transpose()?
                        .unwrap_or(ptr::null());
                    storage.string(&mut o.serial_number);
                    storage.retain_fd(&mut o.android_fd)?;
                    storage.keep(o).cast()
                }
                #[cfg(all(feature = "serial", target_os = "ios"))]
                Endpoint::Serial(_) => return Err(unavailable_transport(Transport::Serial)),
                #[cfg(all(feature = "serial", not(target_os = "ios")))]
                Endpoint::Serial(e) => {
                    let mut o: allblue_serial_open_opts_t = versioned(ep.options.cast())?;
                    o.struct_size = size_of_val(&o) as u32;
                    o.path = storage.text(&e.path)?;
                    storage.retain_fd(&mut o.android_fd)?;
                    storage.keep(o).cast()
                }
                #[cfg(feature = "net")]
                Endpoint::Tcp(_) => {
                    let mut o: allblue_tcp_endpoint_t = versioned(ep.options.cast())?;
                    o.struct_size = size_of_val(&o) as u32;
                    storage.string(&mut o.host);
                    o.bind = storage.binding(o.bind);
                    o.wifi = storage.wifi(o.wifi)?;
                    storage.keep(o).cast()
                }
                #[cfg(feature = "net")]
                Endpoint::Udp(_) => {
                    let mut o: allblue_udp_endpoint_t = versioned(ep.options.cast())?;
                    o.struct_size = size_of_val(&o) as u32;
                    storage.string(&mut o.remote_host);
                    storage.string(&mut o.multicast_group);
                    o.bind = storage.binding(o.bind);
                    o.wifi = storage.wifi(o.wifi)?;
                    storage.keep(o).cast()
                }
                Endpoint::Custom(_) => {
                    return Err(invalid("Expected a native endpoint descriptor"))
                }
            }
        };
        Ok(Self {
            descriptor: allblue_endpoint_t {
                struct_size: size_of::<allblue_endpoint_t>() as u32,
                kind: ep.kind,
                options,
            },
            _storage: storage,
        })
    }
}
