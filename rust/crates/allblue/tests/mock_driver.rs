use allblue::{
    CustomFlowConfig, Endpoint, FlowController, FlowDecision, InboundSink, RawDriver, Result,
    Transport,
};
use std::sync::{Arc, Mutex, PoisonError};

pub struct MockDriver {
    pub sink: Arc<dyn InboundSink>,
    pub packets: Mutex<Vec<Vec<u8>>>,
}
pub fn endpoint() -> Endpoint {
    Endpoint::Custom(Box::new(|sink| {
        Ok(Box::new(MockDriver {
            sink,
            packets: Mutex::default(),
        }))
    }))
}

impl RawDriver for MockDriver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        182
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(packet.to_vec());
        self.sink.push_data(packet);
        Ok(packet.len())
    }
    fn close(&self) -> Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
pub fn flow() -> CustomFlowConfig {
    struct Credits;
    impl FlowController for Credits {
        fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
            FlowDecision {
                credit_delta: packet.first().copied().unwrap_or(0).into(),
                new_mtu: None,
            }
        }
    }
    CustomFlowConfig {
        initial_credits: 0,
        initial_mtu: Some(128),
        controller: Arc::new(Credits),
    }
}
