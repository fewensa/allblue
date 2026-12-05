use crate::{CustomFlowConfig, OverflowPolicy, WriteMode};
use std::time::Duration;

#[derive(Clone)]
pub struct ChannelConfig {
    pub ring_capacity: usize,
    pub overflow_policy: OverflowPolicy,
    pub write_mode: WriteMode,
    pub override_chunk_size: Option<usize>,
    pub ivt_fallback_on_credit_timeout: bool,
    pub ivt_initial_credits: u32,
    pub ivt_initial_mtu: Option<usize>,
    pub custom_flow: Option<CustomFlowConfig>,
    pub inter_chunk_delay: Duration,
    pub write_stall_timeout: Option<Duration>,
}

impl ChannelConfig {
    pub fn with_ivt_fallback_on_credit_timeout(mut self, enabled: bool) -> Self {
        self.ivt_fallback_on_credit_timeout = enabled;
        self
    }
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            ring_capacity: crate::DEFAULT_RING_CAPACITY,
            overflow_policy: OverflowPolicy::TransportDefault,
            write_mode: WriteMode::Chunked,
            override_chunk_size: None,
            ivt_fallback_on_credit_timeout: false,
            ivt_initial_credits: 0,
            ivt_initial_mtu: None,
            custom_flow: None,
            inter_chunk_delay: Duration::ZERO,
            write_stall_timeout: None,
        }
    }
}
