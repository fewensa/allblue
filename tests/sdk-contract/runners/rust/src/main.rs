#[path = "../../../peer/contract_peer.rs"]
mod peer;
use allblue::*;
use futures_lite::future::{block_on, poll_once};
use peer::{HidPeer, Parser, Peer};
use std::{
    collections::HashMap,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn bytes(s: &str) -> Vec<u8> {
    if s == "-" {
        return vec![];
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
fn num(s: &str) -> usize {
    s.parse().unwrap()
}
fn ms(s: &str) -> Duration {
    Duration::from_millis(s.parse().unwrap())
}
fn code(s: &str) -> ErrorCode {
    use ErrorCode::*;
    [
        InvalidArg,
        NotFound,
        Permission,
        Timeout,
        Disconnected,
        PacketTooBig,
        Unsupported,
        Busy,
        Io,
        Internal,
    ][s.parse::<i32>().unwrap().unsigned_abs() as usize - 1]
}

enum Sdk {
    Sync(Channel),
    Async(AsyncChannel),
}
macro_rules! invoke {
    ($c:expr,$method:ident($($a:expr),*)) => {match $c {
        Sdk::Sync(c)=>c.$method($($a),*), Sdk::Async(c)=>block_on(c.$method($($a),*)) }};
}
macro_rules! direct {
    ($c:expr,$method:ident($($a:expr),*)) => {match $c {
        Sdk::Sync(c)=>c.$method($($a),*), Sdk::Async(c)=>c.$method($($a),*) }};
}

fn channel_case(async_mode: bool, steps: &[Vec<&str>]) {
    let open = &steps[0];
    let selected = match open[0] {
        "OPEN_CHANNEL" => open[2].parse::<i32>().unwrap(),
        "OPEN_CHANNEL_WITHOUT_FF03" => {
            assert_eq!(open[2], "3");
            contract_profile::contract_missing_ff03_mode()
        }
        op => panic!("unexpected channel setup {op}"),
    };
    let mode = match selected {
        0 => WriteMode::Default,
        1 => WriteMode::SinglePacket,
        2 => WriteMode::Chunked,
        3 => WriteMode::IvtFf03,
        1000 => WriteMode::CustomFlow,
        _ => panic!("invalid mode"),
    };
    let (sync, peer) = Peer::open(num(open[1]), mode, num(open[3]));
    let ch = Arc::new(if async_mode {
        Sdk::Async(sync.into_async())
    } else {
        Sdk::Sync(sync)
    });
    let mut watchers = HashMap::new();
    let mut states = None;
    let mut tasks: Vec<thread::JoinHandle<()>> = Vec::new();
    let mut elapsed = Duration::ZERO;
    for step in &steps[1..] {
        let op = step[0];
        let now = Instant::now();
        match op {
            "WATCH_OPEN" => {
                assert!(watchers.insert(step[1], direct!(&*ch, watch())).is_none());
            }
            "WATCH_CLOSE" => watchers.remove(step[1]).unwrap().close(),
            "WATCH_STATE_OPEN" => states = Some(direct!(&*ch, watch_state())),
            "ASSERT_DISCONNECTED_EVENT" => {
                for task in tasks.drain(..) {
                    task.join().unwrap();
                }
                let watcher = states.as_ref().unwrap();
                loop {
                    if watcher.try_next().unwrap().unwrap() == ConnectionState::Disconnected {
                        break;
                    }
                }
            }
            "PEER_PUSH_RX" => peer.sink.push_data(&bytes(step[1])),
            "PEER_PUSH_FLOW" => peer.sink.push_flow_control(&bytes(step[1])),
            "PEER_READY" => peer.ready(step[1] == "1"),
            "PEER_FLOW_AFTER_TX" => peer.flow_after_write(num(step[1]), bytes(step[2])),
            "PEER_TX_RULE" => peer.fault(num(step[1]), code(step[2])),
            "PEER_SCHEDULE_RX"
            | "PEER_SCHEDULE_FLOW"
            | "PEER_SCHEDULE_READY"
            | "SCHEDULE_DISCONNECT"
            | "SCHEDULE_CLOSE" => {
                let delay = ms(step[1]);
                let data = step.get(2).map(|v| bytes(v)).unwrap_or_default();
                let peer = peer.clone();
                let ch = ch.clone();
                let op = op.to_string();
                tasks.push(thread::spawn(move || {
                    thread::sleep(delay);
                    match op.as_str() {
                        "PEER_SCHEDULE_RX" => peer.sink.push_data(&data),
                        "PEER_SCHEDULE_FLOW" => peer.sink.push_flow_control(&data),
                        "PEER_SCHEDULE_READY" => peer.ready(true),
                        "SCHEDULE_DISCONNECT" => peer
                            .sink
                            .notify_state_changed(ConnectionState::Disconnected),
                        _ => invoke!(&*ch, close()).unwrap(),
                    }
                }));
            }
            "ASSERT_READ"
            | "ASSERT_READ_EXACT"
            | "ASSERT_TRY_READ"
            | "ASSERT_READ_STATUS"
            | "ASSERT_EXACT_STATUS" => {
                let mut buf = vec![0; num(step[1])];
                let result = match op {
                    "ASSERT_TRY_READ" => direct!(&*ch, try_read(&mut buf)),
                    "ASSERT_READ" | "ASSERT_READ_STATUS" => {
                        invoke!(&*ch, read(&mut buf, Some(ms(step[2]))))
                    }
                    _ => invoke!(&*ch, read_exact(&mut buf, ms(step[2]))).map(|_| buf.len()),
                };
                if op.ends_with("_STATUS") {
                    assert_eq!(result.unwrap_err().code(), code(step[3]));
                } else {
                    buf.truncate(result.unwrap());
                    assert_eq!(buf, bytes(step.last().unwrap()));
                }
            }
            "CLEAR_READ_BUFFER" => direct!(&*ch, clear_read_buffer()).unwrap(),
            "ASSERT_WATCH_NEXT" => {
                let data = bytes(step[2]);
                let mut buf = vec![0; data.len()];
                assert_eq!(watchers[step[1]].try_read(&mut buf).unwrap(), data.len());
                assert_eq!(buf, data);
            }
            "ASSERT_NET_TRANSPORT" => assert_eq!(Transport::Net as usize, num(step[1])),
            "ASSERT_ELAPSED" => assert!(
                elapsed >= ms(step[1]) && elapsed < ms(step[2]),
                "{elapsed:?}"
            ),
            "SET_CUSTOM_FLOW" => direct!(
                &*ch,
                set_custom_flow(CustomFlowConfig {
                    controller: Arc::new(Parser),
                    initial_credits: step[1].parse().unwrap(),
                    initial_mtu: Some(num(step[2]))
                })
            )
            .unwrap(),
            "UNSET_CUSTOM_FLOW" => direct!(&*ch, set_custom_flow(None)).unwrap(),
            "ASSERT_WRITE" | "ASSERT_WRITE_ERROR" => {
                let result = invoke!(&*ch, write(&bytes(step[1]), WriteMode::Default));
                let status = step.last().unwrap();
                if *status == "0" {
                    result.unwrap()
                } else {
                    let err = result.unwrap_err();
                    assert_eq!(err.code() as i32, status.parse::<i32>().unwrap());
                    if op == "ASSERT_WRITE_ERROR" {
                        assert_eq!(format!("{:?}", err.code()), step[2]);
                        assert!(!err.message().is_empty());
                    }
                }
            }
            "ASSERT_PACKET" => assert_eq!(peer.pop(), Some(bytes(step[1]))),
            "ASSERT_TX_EMPTY" => assert_eq!(peer.pop(), None),
            "ASSERT_CLOSE" => invoke!(&*ch, close()).unwrap(),
            "ASSERT_CANCEL_PENDING" => {
                let Sdk::Async(c) = &*ch else {
                    panic!("requires async read")
                };
                let mut buf = [0];
                let mut pending = Box::pin(c.read_exact(&mut buf, Duration::from_secs(2)));
                assert!(block_on(poll_once(&mut pending)).is_none());
                thread::sleep(ms(step[1]));
                drop(pending);
            }
            _ => panic!("unknown operation {op}"),
        }
        elapsed = now.elapsed();
        assertion(op);
    }
    for task in tasks {
        task.join().unwrap()
    }
}

fn hid_case(steps: &[Vec<&str>]) {
    assert_eq!(steps[0][0], "OPEN_HID");
    let (peer, dev, sink) = HidPeer::open(steps[0][1] == "1");
    let mut watcher = None;
    for s in &steps[1..] {
        match s[0] {
            "HID_OUTPUT" => {
                let data = bytes(s[2]);
                assert_eq!(
                    dev.write_output_report(s[1].parse().unwrap(), &data)
                        .unwrap(),
                    data.len()
                );
            }
            "ASSERT_OUTPUT" => assert_eq!(
                peer.outputs.lock().unwrap().pop_front(),
                Some((s[1].parse().unwrap(), bytes(s[2])))
            ),
            "PEER_INPUT" => sink.input(s[1].parse().unwrap(), &bytes(s[2])).unwrap(),
            "HID_SEND_FEATURE" => dev
                .send_feature_report(s[1].parse().unwrap(), &bytes(s[2]))
                .unwrap(),
            "ASSERT_FEATURE" | "ASSERT_FEATURE_STATUS" => {
                let mut buf = [0; 4096];
                let result = dev.get_feature_report(s[1].parse().unwrap(), &mut buf);
                if s[0] == "ASSERT_FEATURE" {
                    assert_eq!(buf[..result.unwrap()], bytes(s[2]));
                } else {
                    assert_eq!(
                        result.unwrap_err().code as i32,
                        s[2].parse::<i32>().unwrap()
                    );
                }
            }
            "ASSERT_INPUT" | "ASSERT_INPUT_STATUS" => {
                let mut buf = vec![0; num(s[1])];
                let status = s[0].ends_with("_STATUS");
                let result = dev
                    .read_input_report(&mut buf, Some(if status { ms(s[2]) } else { ms("1000") }));
                if status {
                    assert_eq!(
                        result.unwrap_err().code as i32,
                        s[3].parse::<i32>().unwrap()
                    );
                } else {
                    let (id, n) = result.unwrap();
                    assert_eq!(id, num(s[2]) as u8);
                    assert_eq!(buf[..n], bytes(s[3]));
                }
            }
            "HID_WATCH" => watcher = Some(dev.watch_input_reports()),
            "ASSERT_HID_WATCH" => {
                let report = watcher.as_mut().unwrap().next().unwrap();
                assert_eq!(report.report_id, num(s[1]) as u8);
                assert_eq!(&*report.payload, bytes(s[2]));
            }
            "HID_CLEAR" => dev.clear_read_buffer().unwrap(),
            "HID_CLOSE" => dev.close().unwrap(),
            op => panic!("unknown HID operation {op}"),
        }
        assertion(s[0]);
    }
}

thread_local! {static COUNT:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};}
fn assertion(op: &str) {
    if op.starts_with("ASSERT_") {
        COUNT.with(|c| c.set(c.get() + 1))
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[2]).unwrap();
    let mut lines = text.lines();
    while let Some(header) = lines.next() {
        let h: Vec<_> = header.split_whitespace().collect();
        assert_eq!(h[0], "CASE");
        let mut steps = Vec::new();
        loop {
            let line = lines.next().expect("missing END_CASE");
            if line == "END_CASE" {
                break;
            }
            steps.push(line.split_whitespace().collect::<Vec<_>>())
        }
        COUNT.with(|c| c.set(0));
        if steps[0][0] == "OPEN_HID" {
            hid_case(&steps)
        } else {
            channel_case(args[1] == "rust-async", &steps)
        }
        println!(
            "CONTRACT_PASS {} {} {}",
            args[1],
            h[1],
            COUNT.with(|c| c.get())
        );
    }
}
