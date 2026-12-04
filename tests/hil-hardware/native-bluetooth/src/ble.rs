use crate::Result;
use allblue_ble::{
    backend::default_backend, BleChannelDriver, BleEndpoint, BleProfile, BleWriteRequest, Uuid,
    WriteControl,
};
use allblue_core::{Channel, ErrorCode, WriteMode};
use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

const BUDGET: Duration = Duration::from_millis(250);
const MARGIN: Duration = Duration::from_millis(500);
const WAIT: Duration = Duration::from_secs(2);
const SINK: Uuid = Uuid::assigned(0xff04);

pub fn scan() -> Result {
    let watcher = allblue_ble::discover(&default_backend(), None)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = HashSet::new();
    while Instant::now() < deadline {
        if let Some(device) = watcher.try_next()? {
            if seen.insert((device.id.clone(), device.name.clone())) {
                println!("ble_sighting id={:?} name={:?}", device.id, device.name);
            }
        } else {
            thread::sleep(Duration::from_millis(10));
        }
    }
    watcher.close();
    if seen.is_empty() {
        return Err("No BLE advertisements observed during the 5 s scan".into());
    }
    Ok(())
}

pub fn run(probe: &str, id: &str) -> Result {
    if !cfg!(any(target_os = "macos", target_os = "windows"))
        || (probe == "apple-notify" && !cfg!(target_os = "macos"))
    {
        return Err(
            "Probe requires a macOS or Windows Bluetooth bench (apple-notify requires macOS)"
                .into(),
        );
    }
    let mut endpoint = BleEndpoint::new(id);
    endpoint.profile = BleProfile::IvtFf00;
    let backend = default_backend();
    let channel = BleChannelDriver::open(&backend, endpoint)?;
    let result = match probe {
        "ble-deadline" => deadline(&channel),
        "ble-late-ack" => late_ack(&channel),
        "ble-cancel" => interrupt(&channel, false),
        "ble-disconnect" => interrupt(&channel, true),
        "ble-backpressure" => backpressure(&channel),
        "apple-notify" => apple_notify(&channel),
        _ => unreachable!(),
    };
    let close = channel.close();
    result?;
    close?;
    Ok(())
}

fn write(
    channel: &Channel,
    payload: &[u8],
    target: Option<Uuid>,
    budget: Duration,
    origin: Instant,
) -> (Duration, allblue_core::Result<()>) {
    let control = WriteControl::new(Instant::now() + budget);
    write_controlled(channel, payload, target, &control, origin)
}

fn write_controlled(
    channel: &Channel,
    payload: &[u8],
    target: Option<Uuid>,
    control: &WriteControl,
    origin: Instant,
) -> (Duration, allblue_core::Result<()>) {
    let request = BleWriteRequest {
        characteristic_uuid: target,
        with_response: Some(target.is_none()),
        mode: WriteMode::Chunked,
    };
    let start = Instant::now();
    println!(
        "write_start tag={:?} len={} t_ms={} utc_ms={}",
        &payload[..payload.len().min(5)],
        payload.len(),
        (start - origin).as_millis(),
        crate::utc_ms()
    );
    let result =
        BleChannelDriver::write_characteristic_with_control(channel, payload, request, control);
    let elapsed = start.elapsed();
    let result_time = origin.elapsed().as_millis();
    match &result {
        Ok(()) => println!("write_result t_ms={result_time} elapsed_ms={} Ok", elapsed.as_millis()),
        Err(error) => println!(
            "write_result t_ms={result_time} elapsed_ms={} code={:?} confirmed={} delivery_unknown={}",
            elapsed.as_millis(), error.code(), error.bytes_written(), error.delivery_unknown(),
        ),
    }
    (elapsed, result)
}

fn sleep_until(deadline: Instant) {
    thread::sleep(deadline.saturating_duration_since(Instant::now()));
}

fn timeout(call: (Duration, allblue_core::Result<()>), submitted_ack: bool) -> Result {
    match call {
        (elapsed, Err(e))
            if elapsed <= MARGIN
                && e.code() == ErrorCode::Timeout
                && (!submitted_ack || (e.bytes_written() == 0 && e.delivery_unknown())) =>
        {
            Ok(())
        }
        (elapsed, result) => {
            Err(format!("Expected timeout by 500 ms, got {result:?} at {elapsed:?}").into())
        }
    }
}

fn echo(channel: &Channel, payload: &[u8]) -> Result {
    let mut received = vec![0; payload.len()];
    channel.read_exact(&mut received, WAIT)?;
    if received != payload {
        return Err(format!("Expected {payload:?}, received {received:?}").into());
    }
    println!("received bytes={received:?} utc_ms={}", crate::utc_ms());
    Ok(())
}

fn quiet(channel: &Channel) -> Result {
    let mut extra = [0];
    match channel.read(&mut extra, Some(Duration::from_millis(100))) {
        Err(e) if e.code() == ErrorCode::Timeout => Ok(()),
        result => {
            Err(format!("Expected a quiet receive stream, got {result:?}, bytes={extra:?}").into())
        }
    }
}

fn deadline(channel: &Channel) -> Result {
    let origin = Instant::now();
    timeout(write(channel, b"ABH-A", None, BUDGET, origin), true)?;
    let (elapsed, b) = write(channel, b"ABH-B", None, BUDGET, origin);

    // Probe the same link after the physical acknowledgement has drained,
    // even if the immediate same-characteristic write B timed out.
    sleep_until(origin + Duration::from_millis(1600));
    write(channel, b"ABH-C", None, BUDGET, origin).1?;
    b?;
    echo(channel, b"ABH-AABH-BABH-C")?;
    quiet(channel)?;
    if elapsed > MARGIN {
        return Err(format!("Write B exceeded 500 ms: {elapsed:?}").into());
    }
    Ok(())
}

fn late_ack(channel: &Channel) -> Result {
    let origin = Instant::now();
    timeout(write(channel, b"ABH-A", None, BUDGET, origin), true)?;
    sleep_until(origin + Duration::from_millis(1100));
    let (elapsed, b) = write(channel, b"ABH-E", None, BUDGET, origin);
    match b {
        Err(e)
            if elapsed <= MARGIN
                && !e.delivery_unknown()
                && matches!(
                    e.code(),
                    ErrorCode::Io | ErrorCode::Permission | ErrorCode::Unsupported
                ) => {}
        result => {
            return Err(
                format!("Expected B's own ATT rejection before 500 ms, got {result:?}").into(),
            )
        }
    }
    echo(channel, b"ABH-A")?;
    write(channel, b"ABH-C", None, BUDGET, origin).1?;
    echo(channel, b"ABH-C")?;
    quiet(channel)
}

fn interrupt(channel: &Channel, close: bool) -> Result {
    let origin = Instant::now();
    let control = WriteControl::new(origin + WAIT);
    thread::scope(|scope| -> Result {
        let writer = scope.spawn(|| {
            let mut payload = vec![0x5a; 1024];
            payload[..5].copy_from_slice(b"ABH-A");
            write_controlled(channel, &payload, None, &control, origin).1
        });
        sleep_until(origin + Duration::from_millis(100));
        let started = Instant::now();
        let (action, expected) = if close {
            println!("close_start t_ms={}", origin.elapsed().as_millis());
            channel.close()?;
            ("close", ErrorCode::Disconnected)
        } else {
            println!("cancel_start t_ms={}", origin.elapsed().as_millis());
            control.cancel();
            ("cancel", ErrorCode::Cancelled)
        };
        let outcome = writer.join().map_err(|_| "Write worker panicked")?;
        let elapsed = started.elapsed();
        println!("{action}_elapsed_ms={}", elapsed.as_millis());
        if !matches!(&outcome, Err(e) if e.code() == expected) || elapsed > MARGIN {
            return Err(
                format!("Expected {expected:?} by 500 ms, got {outcome:?} at {elapsed:?}").into(),
            );
        }
        Ok(())
    })?;
    if !close {
        sleep_until(origin + Duration::from_millis(1600));
        channel.clear_read_buffer();
        write(channel, b"ABH-C", None, BUDGET, origin).1?;
        echo(channel, b"ABH-C")?;
    }
    Ok(())
}

fn backpressure(channel: &Channel) -> Result {
    let origin = Instant::now();
    let data = vec![0x5a; 512 * 1024];
    timeout(write(channel, &data, Some(SINK), BUDGET, origin), false)?;
    write(channel, b"ABH-C", None, BUDGET, origin).1?;
    echo(channel, b"ABH-C")
}

fn apple_notify(channel: &Channel) -> Result {
    use allblue_ble::{BleReadControl, BleReadMatcher};

    let origin = Instant::now();
    let service = Uuid::assigned(0xff00);
    let notify = Uuid::assigned(0xff01);
    let driver = channel
        .driver_as::<BleChannelDriver>()
        .ok_or("BLE driver missing")?;
    let matcher = BleReadMatcher::new(0, b"R".to_vec(), Some(2))?;
    let begin = |label, control: &BleReadControl, matcher| {
        println!(
            "read_attempt label={label} t_ms={} utc_ms={}",
            origin.elapsed().as_millis(),
            crate::utc_ms()
        );
        driver.begin_read_with_control(service, notify, matcher, control)
    };
    let untagged = BleReadControl::new(Instant::now() + WAIT);
    let outcome = begin("untagged", &untagged, None).and_then(|op| op.wait(WAIT));
    expect_read_error(outcome, ErrorCode::Unsupported)?;

    write(channel, b"N0", None, BUDGET, origin).1?;
    let control = BleReadControl::new(Instant::now() + Duration::from_secs(1));
    let read = begin("R1", &control, Some(matcher.clone()))?;
    if read.wait(Duration::from_millis(50))?.is_some() {
        return Err("Read completed in the first 50 ms slice".into());
    }
    echo(channel, b"N0N1")?;
    if read.wait(WAIT)?.as_deref() != Some(b"R1") {
        return Err("Expected tagged R1 on the same read handle".into());
    }
    println!("read_reply value=R1 utc_ms={}", crate::utc_ms());
    write(channel, b"N2", None, BUDGET, origin).1?;
    echo(channel, b"N2")?;

    for (reply, note, cancel) in [("R2", b"N3", false), ("R3", b"N4", true)] {
        let start = Instant::now();
        let control = BleReadControl::new(start + if cancel { WAIT } else { BUDGET });
        let read = begin(reply, &control, Some(matcher.clone()))?;
        let expected = if cancel {
            echo(channel, note)?;
            println!("read_cancel label={reply} utc_ms={}", crate::utc_ms());
            control.cancel();
            ErrorCode::Cancelled
        } else {
            ErrorCode::Timeout
        };
        let observed_from = if cancel { Instant::now() } else { start };
        expect_read_error(read.wait(MARGIN), expected)?;
        if observed_from.elapsed() > MARGIN {
            return Err(format!("{reply} exceeded the termination observation bound").into());
        }
        let fresh = BleReadControl::new(Instant::now() + BUDGET);
        let busy =
            begin("busy-probe", &fresh, Some(matcher.clone())).and_then(|op| op.wait(MARGIN));
        expect_read_error(busy, ErrorCode::Busy)?;
        if !cancel {
            echo(channel, note)?;
        }
        // The independently captured reply establishes when the old slot drained.
        thread::sleep(Duration::from_millis(1200));
        expect_read_error(read.wait(Duration::ZERO), expected)?;
        quiet(channel)?;
    }

    let fresh = BleReadControl::new(Instant::now() + WAIT);
    let read = begin("R4", &fresh, Some(matcher.clone()))?;
    if read.wait(WAIT)?.as_deref() != Some(b"R4") {
        return Err("Expected only the fresh R4 reply after the old slots drained".into());
    }
    echo(channel, b"N5")?;
    quiet(channel)?;

    let control = BleReadControl::new(Instant::now() + WAIT);
    let pending = begin("R5", &control, Some(matcher))?;
    echo(channel, b"N6")?;
    channel.close()?;
    expect_read_error(pending.wait(MARGIN), ErrorCode::Disconnected)
}

fn expect_read_error(
    outcome: allblue_core::Result<Option<Vec<u8>>>,
    expected: ErrorCode,
) -> Result {
    if matches!(&outcome, Err(error) if error.code() == expected) {
        println!("read_result code={expected:?} utc_ms={}", crate::utc_ms());
        Ok(())
    } else {
        Err(format!("Expected read result {expected:?}, got {outcome:?}").into())
    }
}
