use crate::{Result, Transport};

const CAPABILITIES: allblue_core::DiscoveryCapabilities = allblue_core::DiscoveryCapabilities {
    ble: cfg!(feature = "ble"),
    classic: cfg!(feature = "classic"),
    usb: cfg!(feature = "usb"),
    serial: cfg!(feature = "serial"),
    net: cfg!(feature = "net"),
};

/// Mask of concrete transports available in this build on the current target.
#[doc(hidden)]
pub const TRANSPORT_MASK: u32 = CAPABILITIES.mask();

const SUPPORTED_TRANSPORTS: [Transport; TRANSPORT_MASK.count_ones() as usize] = {
    let mut transports = [Transport::All; TRANSPORT_MASK.count_ones() as usize];
    let mut source = 0;
    let mut dest = 0;
    while source < Transport::CONCRETE.len() {
        let kind = Transport::CONCRETE[source];
        if CAPABILITIES.supports(kind) {
            transports[dest] = kind;
            dest += 1;
        }
        source += 1;
    }
    transports
};

/// Concrete transports compiled into this build and supported by the target OS.
pub const fn supported_transports() -> &'static [Transport] {
    &SUPPORTED_TRANSPORTS
}

/// Query a transport without inspecting hardware or requesting permission.
pub const fn supports_transport(kind: Transport) -> bool {
    CAPABILITIES.supports(kind)
}

#[doc(hidden)]
pub fn check_transport(kind: Transport) -> Result<()> {
    CAPABILITIES.check(kind)
}
