pub use allblue_classic::accessory::{
    show_accessory_picker, show_accessory_picker_with_timeout, watch_accessories, AccessoryEvent,
    AccessoryWatcher,
};
pub use allblue_classic::{
    ClassicChannelDriver as ClassicDriver, ClassicEndpoint, Uuid, SPP_STANDARD_UUID,
};

#[cfg(feature = "async")]
#[path = "async_accessory.rs"]
mod async_accessory;
#[cfg(feature = "async")]
pub use async_accessory::{
    show_accessory_picker_async, show_accessory_picker_with_timeout_async, watch_accessories_async,
    AsyncAccessoryWatcher,
};
pub use allblue_classic::access::{PairingChallenge, PairingHandler, PairingResponse};
