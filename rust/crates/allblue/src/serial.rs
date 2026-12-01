pub use allblue_serial::{
    DataBits, Parity, SerialChannelDriver as SerialDriver, SerialFlowControl as FlowControl,
    StopBits,
};

/// Native serial settings initialized with a port path and baud rate.
#[derive(Clone)]
pub struct SerialEndpoint(pub(crate) allblue_serial::SerialEndpoint);

impl SerialEndpoint {
    pub fn new(path: impl Into<String>, baud_rate: u32) -> Self {
        Self(allblue_serial::SerialEndpoint {
            baud_rate,
            ..allblue_serial::SerialEndpoint::new(path)
        })
    }
}
impl std::ops::Deref for SerialEndpoint {
    type Target = allblue_serial::SerialEndpoint;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for SerialEndpoint {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
