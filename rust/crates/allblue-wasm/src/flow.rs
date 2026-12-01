//! Independent IVT FF03 and CustomFlow ledgers plus deterministic write-slice planning.

use crate::types::{
    FlowDelta, WriteMode, WriteStep, DEFAULT_MAX_PACKET_SIZE, ERR_DISCONNECTED, ERR_INVALID_ARG,
    ERR_PACKET_TOO_BIG, ERR_UNSUPPORTED,
};

type CustomFlowParser = Box<dyn Fn(&[u8]) -> FlowDelta>;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct CreditLedger {
    credits: u32,
    mtu: Option<usize>,
}

impl CreditLedger {
    fn new(initial_credits: u32, initial_mtu: u32) -> Self {
        Self {
            credits: initial_credits,
            mtu: (initial_mtu > 0).then_some(initial_mtu as usize),
        }
    }

    fn apply_delta(&mut self, delta: FlowDelta) {
        self.credits = self.credits.saturating_add_signed(delta.credit_delta);
        if delta.new_mtu > 0 {
            self.mtu = Some(delta.new_mtu as usize);
        }
    }
}

struct CustomFlowState {
    generation: u64,
    ledger: CreditLedger,
    parser: Option<CustomFlowParser>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReservedCredit {
    mode: WriteMode,
    custom_generation: u64,
}

/// Manages transport readiness, MTU limits, independent flow ledgers, and slice planning.
pub(crate) struct FlowState {
    default_write_mode_raw: i32,
    write_ready: bool,
    max_packet_size: usize,
    override_chunk_size: Option<usize>,
    ivt: CreditLedger,
    custom: Option<CustomFlowState>,
    next_custom_generation: u64,
    in_flight_credit: Option<ReservedCredit>,
}

impl FlowState {
    pub(crate) fn new(write_mode: i32) -> Self {
        Self {
            default_write_mode_raw: write_mode,
            write_ready: true,
            max_packet_size: DEFAULT_MAX_PACKET_SIZE,
            override_chunk_size: None,
            ivt: CreditLedger::default(),
            custom: None,
            next_custom_generation: 1,
            in_flight_credit: None,
        }
    }

    pub(crate) fn set_override_chunk_size(&mut self, override_chunk_size: usize) {
        self.override_chunk_size = (override_chunk_size > 0).then_some(override_chunk_size);
    }

    pub(crate) fn set_write_ready(&mut self, ready: bool) {
        self.write_ready = ready;
    }

    pub(crate) fn is_write_ready(&self) -> bool {
        self.write_ready
    }

    pub(crate) fn set_max_packet_size(&mut self, max_packet_size: usize) {
        self.max_packet_size = max_packet_size;
    }

    pub(crate) fn max_packet_size(&self) -> usize {
        self.max_packet_size
    }

    pub(crate) fn ivt_credits(&self) -> u32 {
        self.ivt.credits
    }

    pub(crate) fn custom_credits(&self) -> Option<u32> {
        self.custom.as_ref().map(|state| state.ledger.credits)
    }

    pub(crate) fn disconnect(&mut self) {
        self.write_ready = false;
        self.in_flight_credit = None;
    }

    pub(crate) fn configure_custom_flow(
        &mut self,
        initial_credits: u32,
        initial_mtu: u32,
        parser: Option<CustomFlowParser>,
    ) {
        let generation = self.bump_custom_generation();
        self.custom = Some(CustomFlowState {
            generation,
            ledger: CreditLedger::new(initial_credits, initial_mtu),
            parser,
        });
    }

    pub(crate) fn clear_custom_flow(&mut self) {
        self.bump_custom_generation();
        self.custom = None;
    }

    pub(crate) fn apply_custom_flow_delta(&mut self, credit_delta: i32, new_mtu: i32) {
        if let Some(custom) = &mut self.custom {
            custom.ledger.apply_delta(FlowDelta {
                credit_delta,
                new_mtu,
            });
        }
    }

    /// Updates both IVT FF03 and any installed custom flow parser independently,
    /// regardless of the channel's configured default write mode.
    pub(crate) fn push_flow_control(&mut self, bytes: &[u8]) {
        if let Some(delta) = parse_ivt_ff03_frame(bytes) {
            self.ivt.apply_delta(delta);
        }
        if let Some(custom) = &mut self.custom {
            if let Some(parser) = &custom.parser {
                let delta = parser(bytes);
                custom.ledger.apply_delta(delta);
            }
        }
    }

    pub(crate) fn plan_next_write_slice(
        &mut self,
        disconnected: bool,
        total_payload_len: usize,
        current_offset: usize,
        mode_override: i32,
    ) -> WriteStep {
        if disconnected {
            return WriteStep::Error(ERR_DISCONNECTED);
        }
        let Some(mode) = self.resolve_mode(mode_override) else {
            return WriteStep::Error(ERR_INVALID_ARG);
        };
        if current_offset > total_payload_len {
            return WriteStep::Error(ERR_INVALID_ARG);
        }
        if current_offset == total_payload_len {
            self.in_flight_credit = None;
            return WriteStep::Done;
        }

        let remaining = total_payload_len - current_offset;
        if mode == WriteMode::SinglePacket {
            if remaining > self.max_packet_size {
                return WriteStep::Error(ERR_PACKET_TOO_BIG);
            }
            if !self.write_ready {
                return WriteStep::WaitBackpressure;
            }
            self.in_flight_credit = None;
            return WriteStep::SendSlice {
                start: current_offset,
                end: total_payload_len,
            };
        }

        if mode == WriteMode::CustomFlow && self.custom.is_none() {
            return WriteStep::Error(ERR_UNSUPPORTED);
        }
        if !self.write_ready {
            return WriteStep::WaitBackpressure;
        }

        let peer_mtu = match mode {
            WriteMode::IvtFf03 => {
                if self.ivt.credits == 0 {
                    return WriteStep::WaitCredit;
                }
                self.ivt.mtu
            }
            WriteMode::CustomFlow => {
                let Some(custom) = &self.custom else {
                    return WriteStep::Error(ERR_UNSUPPORTED);
                };
                if custom.ledger.credits == 0 {
                    return WriteStep::WaitCredit;
                }
                custom.ledger.mtu
            }
            _ => None,
        };

        let limit = self
            .override_chunk_size
            .into_iter()
            .chain(peer_mtu)
            .fold(self.max_packet_size, usize::min);
        if limit == 0 {
            return WriteStep::Error(ERR_INVALID_ARG);
        }

        match mode {
            WriteMode::IvtFf03 => {
                self.ivt.credits -= 1;
                self.in_flight_credit = Some(ReservedCredit {
                    mode: WriteMode::IvtFf03,
                    custom_generation: 0,
                });
            }
            WriteMode::CustomFlow => {
                if let Some(custom) = &mut self.custom {
                    custom.ledger.credits -= 1;
                    self.in_flight_credit = Some(ReservedCredit {
                        mode: WriteMode::CustomFlow,
                        custom_generation: custom.generation,
                    });
                }
            }
            _ => {
                self.in_flight_credit = None;
            }
        }

        let slice_len = remaining.min(limit);
        WriteStep::SendSlice {
            start: current_offset,
            end: current_offset + slice_len,
        }
    }

    pub(crate) fn consume_write_slice(&mut self) {
        self.in_flight_credit = None;
    }

    pub(crate) fn refund_write_credit(&mut self) -> bool {
        let Some(reserved) = self.in_flight_credit.take() else {
            return false;
        };
        match reserved.mode {
            WriteMode::IvtFf03 => {
                self.ivt.credits = self.ivt.credits.saturating_add(1);
                true
            }
            WriteMode::CustomFlow => {
                if let Some(custom) = &mut self.custom {
                    if custom.generation == reserved.custom_generation {
                        custom.ledger.credits = custom.ledger.credits.saturating_add(1);
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn resolve_mode(&self, mode_override: i32) -> Option<WriteMode> {
        let override_mode = WriteMode::from_i32(mode_override)?;
        if override_mode == WriteMode::Default {
            let configured = WriteMode::from_i32(self.default_write_mode_raw)?;
            Some(override_mode.resolve(configured))
        } else {
            Some(override_mode)
        }
    }

    fn bump_custom_generation(&mut self) -> u64 {
        let current = self.next_custom_generation;
        self.next_custom_generation = self.next_custom_generation.wrapping_add(1).max(1);
        current
    }
}

fn parse_ivt_ff03_frame(bytes: &[u8]) -> Option<FlowDelta> {
    match bytes {
        [0x01, delta, ..] => Some(FlowDelta {
            credit_delta: i32::from(*delta),
            new_mtu: 0,
        }),
        [0x02, low, high, ..] => {
            let mtu = i32::from(u16::from_le_bytes([*low, *high]));
            (mtu > 0).then_some(FlowDelta {
                credit_delta: 0,
                new_mtu: mtu,
            })
        }
        _ => None,
    }
}
