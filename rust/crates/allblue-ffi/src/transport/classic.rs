use super::options::{capacity, string};
use super::*;
use allblue_classic::{
    backend::NativeBackend, discovery::ScanSink, ClassicBackend, ClassicChannelDriver,
    ClassicDevice, ClassicEndpoint,
};
use std::time::Duration;

struct Sink(Arc<dyn DiscoverySink>);
impl ScanSink for Sink {
    fn complete(&self) {
        self.0.complete();
    }
    fn found(&self, device: ClassicDevice) {
        self.0.push_device(device.into());
    }
    fn report_error(&self, error: Error) {
        self.0.report_error(error);
    }
}
fn native() -> NativeBackend {
    Default::default()
}

pub(super) const HOOKS: Hooks = Hooks {
    snapshot: || allblue_classic::devices(&native(), None),
    start: |sink| start(sink, true),
};
pub(super) fn start(
    sink: Arc<dyn DiscoverySink>,
    include_cached: bool,
) -> Result<Box<dyn DiscoveryBackend>> {
    let backend = native();
    if include_cached {
        for device in allblue_classic::devices(&backend, None)? {
            sink.push_device(device);
        }
    }
    backend.start_scan(Arc::new(Sink(sink)))
}

pub(super) unsafe fn endpoint(opts: allblue_classic_open_opts_t) -> Result<ClassicEndpoint> {
    // SAFETY: the caller borrows these C strings for the duration of the open call.
    let (id, uuid, protocol) = unsafe {
        (
            string(opts.device_id)?,
            string(opts.spp_uuid)?,
            string(opts.mfi_protocol)?,
        )
    };
    let mut ep = ClassicEndpoint::new(id.ok_or_else(|| invalid("Missing Classic device ID"))?);
    if let Some(uuid) = uuid {
        ep.spp_uuid = uuid.parse().map_err(|_| invalid("Invalid SPP UUID"))?;
    }
    ep.rfcomm_channel = (opts.rfcomm_channel != 0).then_some(opts.rfcomm_channel);
    ep.mfi_protocol = protocol;
    ep.secure = opts.secure != 0;
    ep.channel.overflow_policy = crate::boundary::overflow(opts.overflow_policy)?;
    ep.channel.ring_capacity = capacity(opts.ring_capacity);
    if opts.connect_timeout_ms != 0 {
        ep.connect_timeout = Duration::from_millis(opts.connect_timeout_ms.into());
    }
    Ok(ep)
}

pub(super) unsafe fn open(opts: allblue_classic_open_opts_t) -> Result<ChannelHandle> {
    // SAFETY: the caller keeps option pointers live through parsing.
    let ep = unsafe { endpoint(opts)? };
    ClassicChannelDriver::open(&native(), ep).map(ChannelHandle::new)
}
