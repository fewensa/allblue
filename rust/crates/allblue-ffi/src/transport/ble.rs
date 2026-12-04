use super::options::{capacity, string};
use super::*;
use crate::boundary::mode;
use crate::flow::Parsers;
use allblue_ble::{
    backend::default_backend, Advertisement, BleBackend, BleChannelDriver, BleEndpoint, BleProfile,
    CustomProfile, ScanSink, WritePropertyMode,
};
use std::time::Duration;

struct Sink(Arc<dyn DiscoverySink>);
impl ScanSink for Sink {
    fn advertisement(&self, ad: Advertisement) {
        self.0.push_device(ad.into());
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}

pub(super) const HOOKS: Hooks = Hooks {
    snapshot: || allblue_ble::devices(&default_backend(), None),
    start: |sink| default_backend().start_scan(Arc::new(Sink(sink))),
};

pub(super) unsafe fn open(opts: allblue_ble_open_opts_t) -> Result<ChannelHandle> {
    // SAFETY: all non-null option pointers are borrowed from the caller through this call.
    let (endpoint, parsers) = unsafe { endpoint(opts)? };
    let core = BleChannelDriver::open(&default_backend(), endpoint)?;
    Ok(ChannelHandle { core, parsers })
}

pub(super) unsafe fn endpoint(opts: allblue_ble_open_opts_t) -> Result<(BleEndpoint, Parsers)> {
    // SAFETY: the caller keeps the endpoint strings and versioned flow descriptor readable.
    unsafe {
        let id = string(opts.device_id)?.ok_or_else(|| invalid("Missing BLE device ID"))?;
        let mut ep = BleEndpoint::new(id);
        ep.service_selection_order = match opts.service_selection_order {
            0 => allblue_ble::BleServiceSelectionOrder::Auto,
            1 => allblue_ble::BleServiceSelectionOrder::DeclarationOrder,
            _ => return Err(invalid("Invalid service order")),
        };
        ep.inter_chunk_delay = Duration::from_millis(opts.inter_chunk_delay_ms.into());
        if opts.profile_candidate_count != 0 {
            use allblue_ble::{BleProfileCandidate, BleUuidMatch};
            if opts.profile_candidates.is_null()
                || opts.profile_candidate_count
                    > isize::MAX as usize / size_of::<allblue_ble_profile_candidate_t>()
            {
                return Err(invalid("Invalid BLE candidate list"));
            }
            let selector = |value: allblue_ble_uuid_match_t| -> Result<Option<BleUuidMatch>> {
                let Some(text) = string(value.value)? else {
                    return Ok(None);
                };
                Ok(Some(match value.kind {
                    0 => BleUuidMatch::exact(&text)?,
                    1 => BleUuidMatch::prefix(&text)?,
                    2 => BleUuidMatch::pattern(&text)?,
                    _ => return Err(invalid("Invalid BLE selector kind")),
                }))
            };
            for candidate in
                std::slice::from_raw_parts(opts.profile_candidates, opts.profile_candidate_count)
            {
                ep.profile_candidates.push(BleProfileCandidate {
                    service: selector(candidate.service)?
                        .ok_or_else(|| invalid("Missing service selector"))?,
                    write: selector(candidate.write)?
                        .ok_or_else(|| invalid("Missing write selector"))?,
                    notify: selector(candidate.notify)?,
                    flow: selector(candidate.flow)?,
                });
            }
        }
        if opts.preferred_mtu != 0 && !(23..=517).contains(&opts.preferred_mtu) {
            return Err(invalid("Expected ATT MTU between 23 and 517"));
        }
        ep.preferred_mtu = (opts.preferred_mtu != 0).then_some(opts.preferred_mtu);
        ep.channel.ivt_fallback_on_credit_timeout = opts.ivt_fallback_on_credit_timeout != 0;
        ep.channel.write_stall_timeout = (opts.write_stall_timeout_ms != 0)
            .then(|| Duration::from_millis(opts.write_stall_timeout_ms.into()));
        ep.profile = match opts.profile {
            0 => BleProfile::Auto,
            1 => BleProfile::IvtFf00,
            2 => BleProfile::FscUart,
            1000 => BleProfile::Custom,
            _ => return Err(invalid("Unknown BLE profile")),
        };
        let write_property = match opts.write_with_response {
            -1 => WritePropertyMode::Auto,
            0 => WritePropertyMode::WithoutResponse,
            1 => WritePropertyMode::WithResponse,
            _ => return Err(invalid("Invalid write response mode")),
        };
        ep.write_property = write_property;
        if ep.profile == BleProfile::Custom
            || (ep.profile == BleProfile::Auto && !opts.service_uuid.is_null())
        {
            let service_uuid = string(opts.service_uuid)?
                .ok_or_else(|| invalid("Missing service UUID"))?
                .parse()?;
            let notify_uuid = string(opts.notify_uuid)?.map(|s| s.parse()).transpose()?;
            let flow_uuid = string(opts.flow_uuid)?.map(|s| s.parse()).transpose()?;
            if let Some(write) = string(opts.write_uuid)? {
                ep.profile = BleProfile::Custom;
                ep.custom_profile = Some(CustomProfile {
                    service_uuid,
                    write_uuid: write.parse()?,
                    notify_uuid,
                    flow_uuid,
                    write_property,
                });
            } else {
                ep.service_uuid = Some(service_uuid);
                ep.write_property = write_property;
                ep.notify_uuid = notify_uuid;
                ep.flow_uuid = flow_uuid;
            }
        }
        ep.channel.write_mode = mode(opts.write_mode)?;
        ep.channel.override_chunk_size =
            (opts.override_chunk_size != 0).then_some(opts.override_chunk_size);
        ep.channel.ring_capacity = capacity(opts.ring_capacity);
        if opts.connect_timeout_ms != 0 {
            ep.connect_timeout = Duration::from_millis(opts.connect_timeout_ms.into());
        }
        let parsers = Parsers::default();
        if !opts.custom_flow.is_null() {
            ep.channel.custom_flow = Some(parsers.initial(versioned(opts.custom_flow)?)?);
        } else if ep.channel.write_mode == allblue_core::WriteMode::CustomFlow {
            return Err(invalid("Missing custom flow parser"));
        }
        Ok((ep, parsers))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ble_options.rs"]
mod tests;
