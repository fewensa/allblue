pub use allblue_ble::{
    adapter_state, watch_adapter_state, BleAdapterState, BleChannel, BleChannelDriver as BleDriver,
    BleEndpoint, BleMtu, BleObserver, BleProfile, BleProfile as BleGattProfile,
    BleProfileCandidate, BleReadControl, BleReadMatcher, BleReadOperation, BleReadPolicy,
    BleUuidMatch, BleWriteRequest, CustomProfile, ResolvedProfile, Uuid, WriteControl,
    WritePropertyMode as WriteWithResponse,
};

impl crate::Channel {
    /// Write to a BLE characteristic with a deadline and operation-scoped cancellation.
    pub fn write_ble_with_control(
        &self,
        data: &[u8],
        request: BleWriteRequest,
        control: &WriteControl,
    ) -> crate::Result<()> {
        BleDriver::write_characteristic_with_control(&self.0, data, request, control)
    }
}
