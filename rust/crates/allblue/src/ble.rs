pub use allblue_ble::{
    BleChannelDriver as BleDriver, BleEndpoint, BleProfile, BleProfile as BleGattProfile,
    BleReadControl, BleReadMatcher, BleReadOperation, BleReadPolicy, BleWriteRequest,
    CustomProfile, Uuid, WriteControl, WritePropertyMode as WriteWithResponse,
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
