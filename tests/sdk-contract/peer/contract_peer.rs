use allblue::*;
use allblue_hid::{
    ALLBlueHidDevice, HidError, HidErrorCode, HidInputSink, HidResult, HidTransport,
};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct DriverState {
    ready: bool,
    mtu: usize,
    writes: usize,
    fault: Option<(usize, ErrorCode)>,
    packets: VecDeque<Vec<u8>>,
    feedback: Option<(usize, Arc<dyn InboundSink>, Vec<u8>)>,
}
#[derive(Clone, Default)]
pub struct Driver(Arc<Mutex<DriverState>>);
impl RawDriver for Driver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        self.0.lock().unwrap().mtu
    }
    fn is_write_ready(&self) -> bool {
        self.0.lock().unwrap().ready
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        let mut state = self.0.lock().unwrap();
        state.writes += 1;
        if let Some((index, code)) = state.fault {
            if index == state.writes {
                return Err(Error::new(code, "scripted write failure"));
            }
        }
        state.packets.push_back(bytes.to_vec());
        if state
            .feedback
            .as_ref()
            .is_some_and(|(call, _, _)| *call == state.writes)
        {
            let (_, sink, data) = state.feedback.take().unwrap();
            drop(state);
            sink.push_flow_control(&data);
        }
        Ok(bytes.len())
    }
    fn close(&self) -> Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
#[derive(Clone)]
pub struct Peer {
    pub driver: Driver,
    pub sink: Arc<dyn InboundSink>,
}
impl Peer {
    pub fn open(cap: usize, mode: WriteMode, mtu: usize) -> (Channel, Self) {
        let driver = Driver::default();
        {
            let mut state = driver.0.lock().unwrap();
            state.mtu = mtu;
            state.ready = true;
        }
        let bound = driver.clone();
        let (send, receive) = std::sync::mpsc::channel();
        let endpoint = Endpoint::Custom(Box::new(move |sink| {
            send.send(sink).unwrap();
            Ok(Box::new(bound))
        }));
        let config = ChannelConfig {
            ring_capacity: cap,
            write_mode: mode,
            write_stall_timeout: Some(Duration::from_millis(500)),
            ..Default::default()
        };
        (
            ALLBlue::open_with_config(endpoint, config).unwrap(),
            Self {
                driver,
                sink: receive.recv().unwrap(),
            },
        )
    }
    pub fn ready(&self, ready: bool) {
        self.driver.0.lock().unwrap().ready = ready;
        if ready {
            self.sink.notify_write_ready();
        }
    }
    pub fn fault(&self, call: usize, code: ErrorCode) {
        self.driver.0.lock().unwrap().fault = Some((call, code));
    }
    pub fn flow_after_write(&self, call: usize, data: Vec<u8>) {
        self.driver.0.lock().unwrap().feedback = Some((call, self.sink.clone(), data));
    }
    pub fn pop(&self) -> Option<Vec<u8>> {
        self.driver.0.lock().unwrap().packets.pop_front()
    }
}

pub struct Parser;
impl FlowController for Parser {
    fn parse_flow_packet(&self, bytes: &[u8]) -> FlowDecision {
        let mtu = bytes
            .get(1..3)
            .map(|p| u16::from_le_bytes([p[0], p[1]]) as usize);
        FlowDecision {
            credit_delta: bytes.first().copied().unwrap_or(0).into(),
            new_mtu: mtu,
        }
    }
}

pub struct HidPeer {
    pub outputs: Mutex<VecDeque<(u8, Vec<u8>)>>,
    slots: Mutex<HashMap<u8, Vec<u8>>>,
    features: bool,
}
impl HidPeer {
    pub fn open(features: bool) -> (Arc<Self>, ALLBlueHidDevice, HidInputSink) {
        let peer = Arc::new(Self {
            outputs: Default::default(),
            slots: Default::default(),
            features,
        });
        let (dev, sink) = ALLBlueHidDevice::open_custom(peer.clone());
        (peer, dev, sink)
    }
    fn check(&self) -> HidResult<()> {
        if self.features {
            Ok(())
        } else {
            Err(HidError {
                code: HidErrorCode::Unsupported,
                message: "feature reports unavailable".into(),
                os_error: None,
            })
        }
    }
}
impl HidTransport for HidPeer {
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        self.outputs.lock().unwrap().push_back((id, data.to_vec()));
        Ok(data.len())
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        self.check()?;
        self.slots.lock().unwrap().insert(id, data.to_vec());
        Ok(())
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        self.check()?;
        let slots = self.slots.lock().unwrap();
        let data = slots.get(&id).map(Vec::as_slice).unwrap_or_default();
        let out = buf.get_mut(..data.len()).ok_or_else(|| HidError {
            code: HidErrorCode::PacketTooBig,
            message: "feature buffer too short".into(),
            os_error: None,
        })?;
        out.copy_from_slice(data);
        Ok(data.len())
    }
}
