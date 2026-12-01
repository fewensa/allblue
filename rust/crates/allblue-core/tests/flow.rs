use allblue_core::{
    next_chunk, CustomFlowConfig, Error, ErrorCode, FlowController, FlowDecision, FlowGate,
    RawDriver, Result, Transport, WriteMode,
};
use std::any::Any;
use std::sync::{mpsc, Arc, Weak};
use std::thread;
use std::time::Duration;

const NOW: Option<Duration> = Some(Duration::ZERO);
const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn modes_and_packet_boundaries() -> Result<()> {
    use WriteMode::*;
    assert_eq!(
        [Default, SinglePacket, Chunked, IvtFf03, CustomFlow].map(|m| m as i32),
        [0, 1, 2, 3, 1000]
    );
    assert_eq!(Default.resolve(Default), Chunked);
    assert_eq!(Default.resolve(CustomFlow), CustomFlow);
    assert_eq!(SinglePacket.resolve(Chunked), SinglePacket);
    let data = b"abcdefg";
    assert_eq!(next_chunk(data, SinglePacket, 7, Some(1), None)?, data);
    assert!(
        matches!(next_chunk(data, SinglePacket, 6, None, None), Err(e) if e.code() == ErrorCode::PacketTooBig)
    );
    let first = next_chunk(data, Chunked, 5, Some(4), Some(3))?;
    assert_eq!(first, b"abc");
    let second = next_chunk(&data[first.len()..], Chunked, 2, Some(4), None)?;
    assert_eq!(second, b"de");
    assert_eq!(next_chunk(&data[5..], Chunked, 9, Some(7), None)?, b"fg");
    assert!(
        matches!(next_chunk(data, Chunked, 0, None, None), Err(e) if e.code() == ErrorCode::InvalidArg)
    );
    assert!(next_chunk(&[], Chunked, 0, None, None)?.is_empty());
    Ok(())
}

struct Loopback {
    gate: Arc<FlowGate>,
    fail: bool,
}

impl RawDriver for Loopback {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        512
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.gate.set_write_ready(true);
        if self.fail {
            Err(Error::new(ErrorCode::Io, "Mock write failed"))
        } else {
            Ok(bytes.len())
        }
    }
    fn close(&self) -> Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[test]
fn ff03_requires_both_signals_and_refunds_only_failed_writes() {
    let gate = Arc::new(FlowGate::new(false, 0, Some(20)));
    let writer = gate.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let run = || -> Result<()> {
            let mut driver = Loopback {
                gate: writer.clone(),
                fail: true,
            };
            let permit = writer.reserve(WriteMode::IvtFf03, Some(LIMIT))?;
            assert_eq!(permit.peer_mtu(), Some(300));
            assert!(
                matches!(permit.write_packet(&driver, &[1]), Err(e) if e.code() == ErrorCode::Io)
            );
            driver.fail = false;
            for _ in 0..3 {
                let permit = writer.reserve(WriteMode::IvtFf03, NOW)?;
                let data = [1; 512];
                let packet = next_chunk(
                    &data,
                    WriteMode::IvtFf03,
                    driver.max_packet_size(),
                    None,
                    permit.peer_mtu(),
                )?;
                assert_eq!(permit.write_packet(&driver, packet)?, 300);
            }
            assert!(
                matches!(writer.reserve(WriteMode::IvtFf03, NOW), Err(e) if e.code() == ErrorCode::Timeout)
            );
            Ok(())
        };
        tx.send(run())
    });
    gate.on_flow_frame(&[2, 0x2c, 1]);
    gate.on_flow_frame(&[2, 0, 0]);
    gate.on_flow_frame(&[2, 8]);
    gate.on_flow_frame(&[1, 3]);
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(40)).err(),
        Some(mpsc::RecvTimeoutError::Timeout)
    );
    gate.set_write_ready(true);
    assert!(matches!(rx.recv_timeout(LIMIT), Ok(Ok(()))));
}

struct Protocol;
impl FlowController for Protocol {
    fn parse_flow_packet(&self, bytes: &[u8]) -> FlowDecision {
        match bytes {
            [delta, mtu] => FlowDecision {
                credit_delta: i32::from(*delta as i8),
                new_mtu: Some(usize::from(*mtu)),
            },
            _ => FlowDecision::default(),
        }
    }
}

struct Replace(Weak<FlowGate>);
impl FlowController for Replace {
    fn parse_flow_packet(&self, _: &[u8]) -> FlowDecision {
        if let Some(gate) = self.0.upgrade() {
            gate.set_custom_flow(Some(CustomFlowConfig {
                initial_credits: 0,
                initial_mtu: Some(20),
                controller: Arc::new(Protocol),
            }));
        }
        FlowDecision {
            credit_delta: 9,
            new_mtu: Some(999),
        }
    }
}

#[test]
fn reentrant_parser_replacement_isolates_decisions_and_refunds() {
    let gate = Arc::new(FlowGate::new(true, 0, None));
    gate.set_custom_flow(Some(CustomFlowConfig {
        initial_credits: 1,
        initial_mtu: None,
        controller: Arc::new(Replace(Arc::downgrade(&gate))),
    }));
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mode = WriteMode::CustomFlow;
        let run = || -> Result<()> {
            let old = gate.reserve(mode, NOW)?;
            gate.on_flow_frame(&[]);
            drop(old);
            assert!(matches!(gate.reserve(mode, NOW), Err(e) if e.code() == ErrorCode::Timeout));
            gate.on_flow_frame(&[1, 128]);
            assert_eq!(gate.reserve(mode, NOW)?.peer_mtu(), Some(128));
            gate.on_flow_frame(&[0x80, 0]);
            assert!(matches!(gate.reserve(mode, NOW), Err(e) if e.code() == ErrorCode::Timeout));
            gate.on_flow_frame(&[1, 0]);
            assert_eq!(gate.reserve(mode, NOW)?.peer_mtu(), Some(128));
            gate.set_custom_flow(None);
            assert!(
                matches!(gate.reserve(mode, NOW), Err(e) if e.code() == ErrorCode::Unsupported)
            );
            Ok(())
        };
        tx.send(run())
    });
    assert!(matches!(rx.recv_timeout(LIMIT), Ok(Ok(()))));
}

#[test]
fn disconnect_wakes_all_waiters_and_is_terminal() {
    let gate = Arc::new(FlowGate::new(false, 0, None));
    let (tx, rx) = mpsc::channel();
    for mode in [WriteMode::IvtFf03, WriteMode::Chunked] {
        let waiting = gate.clone();
        let done = tx.clone();
        thread::spawn(move || done.send(waiting.reserve(mode, None).err().map(|e| e.code())));
    }
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(40)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    gate.disconnect();
    gate.set_write_ready(true);
    for _ in 0..2 {
        assert_eq!(rx.recv_timeout(LIMIT), Ok(Some(ErrorCode::Disconnected)));
    }
}

#[test]
fn overlapping_frame_credits_both_independent_balances() -> Result<()> {
    let gate = FlowGate::new(true, 0, None);
    gate.set_custom_flow(Some(CustomFlowConfig {
        initial_credits: 0,
        initial_mtu: None,
        controller: Arc::new(Protocol),
    }));
    gate.on_flow_frame(&[1, 2]);
    let first = gate.reserve(WriteMode::IvtFf03, NOW)?;
    let second = gate.reserve(WriteMode::IvtFf03, NOW)?;
    assert!(
        matches!(gate.reserve(WriteMode::IvtFf03, NOW), Err(e) if e.code() == ErrorCode::Timeout)
    );
    let custom = gate.reserve(WriteMode::CustomFlow, NOW)?;
    assert_eq!(custom.peer_mtu(), Some(2));
    assert!(
        matches!(gate.reserve(WriteMode::CustomFlow, NOW), Err(e) if e.code() == ErrorCode::Timeout)
    );
    drop((first, second, custom));
    Ok(())
}
