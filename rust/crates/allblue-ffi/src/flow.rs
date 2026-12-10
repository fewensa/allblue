use crate::abi::allblue_custom_flow_t;
use crate::boundary::{invalid, Context};
use crate::callback::{lock, Callbacks};
use allblue_core::{Channel, CustomFlowConfig, FlowController, FlowDecision, Result};
use std::sync::{Arc, Mutex, MutexGuard};

struct Parser {
    ctx: Context,
    parse: extern "C" fn(*const u8, usize, *mut i32, *mut i32, *mut std::ffi::c_void),
    calls: Callbacks,
}
impl FlowController for Parser {
    fn parse_flow_packet(&self, bytes: &[u8]) -> FlowDecision {
        let Some(_call) = self.calls.enter() else {
            return FlowDecision::default();
        };
        let (mut credits, mut mtu) = (0, 0);
        (self.parse)(
            bytes.as_ptr(),
            bytes.len(),
            &mut credits,
            &mut mtu,
            self.ctx.ptr(),
        );
        FlowDecision {
            credit_delta: credits,
            new_mtu: usize::try_from(mtu).ok().filter(|n| *n > 0),
        }
    }
}
#[derive(Default)]
struct Slots {
    current: Option<Arc<Parser>>,
    retired: Vec<Arc<Parser>>,
}
#[derive(Default)]
pub(crate) struct Parsers(Mutex<Slots>);
impl Parsers {
    fn config(flow: allblue_custom_flow_t) -> Result<(Arc<Parser>, CustomFlowConfig)> {
        let parser = Arc::new(Parser {
            ctx: Context(flow.user_data),
            parse: flow
                .parse_fn
                .ok_or_else(|| invalid("Missing flow parser"))?,
            calls: Callbacks::default(),
        });
        let config = CustomFlowConfig {
            initial_credits: flow.initial_credits,
            initial_mtu: (flow.initial_mtu != 0).then_some(flow.initial_mtu as usize),
            controller: parser.clone(),
        };
        Ok((parser, config))
    }
    #[cfg(all(
        feature = "ble",
        any(
            windows,
            target_vendor = "apple",
            target_os = "android",
            all(target_os = "linux", not(target_env = "ohos")),
            target_env = "ohos"
        )
    ))]
    pub(crate) fn initial(&self, flow: allblue_custom_flow_t) -> Result<CustomFlowConfig> {
        let (parser, config) = Self::config(flow)?;
        lock(&self.0).current = Some(parser);
        Ok(config)
    }

    pub(crate) fn replace(
        &self,
        channel: &Channel,
        flow: Option<allblue_custom_flow_t>,
    ) -> Result<()> {
        let mut slots = lock(&self.0);
        let mut next = None;
        let config = match flow {
            None => None,
            Some(flow) => {
                let (parser, config) = Self::config(flow)?;
                next = Some(parser);
                Some(config)
            }
        };
        channel.set_custom_flow(config)?;
        let old = std::mem::replace(&mut slots.current, next);
        self.retire(slots, old);
        Ok(())
    }

    pub(crate) fn close(&self) {
        let mut slots = lock(&self.0);
        let old = slots.current.take();
        self.retire(slots, old);
    }

    fn retire(&self, mut slots: MutexGuard<'_, Slots>, old: Option<Arc<Parser>>) {
        if let Some(parser) = old {
            parser.calls.disable();
            slots.retired.push(parser);
        }
        slots.retired.retain(|p| !p.calls.idle());
        let pending = slots.retired.clone();
        drop(slots);
        // A parser can replace itself. Let its own stack unwind; external calls still drain.
        if pending.iter().any(|p| p.calls.reentrant()) {
            return;
        }
        for parser in pending {
            parser.calls.drain();
        }
    }
}
