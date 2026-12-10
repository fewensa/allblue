use crate::SerialEndpoint;
use allblue_core::Result;

/// One complete control transfer. A short transfer is an error.
pub trait UsbControl {
    fn transfer(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<()>;
}
pub trait UsbSerialChip: Send + Sync {
    fn init_and_configure(&mut self, ctrl: &dyn UsbControl, cfg: &SerialEndpoint) -> Result<()>;
    fn set_dtr_rts(&mut self, ctrl: &dyn UsbControl, dtr: bool, rts: bool) -> Result<()>;
    fn decode_inbound(&mut self, packet: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(packet);
    }
}
