//! Trace the native Windows Classic discovery providers without changing ALLBlue discovery.

#[cfg(windows)]
mod radio;
#[cfg(windows)]
mod winrt;

#[cfg(windows)]
use std::{
    io,
    sync::{Mutex, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};

#[cfg(windows)]
type ProbeResult<T> = Result<T, Box<dyn std::error::Error>>;

#[cfg(windows)]
static TRACE: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());
#[cfg(windows)]
static SCAN_WINDOW: OnceLock<ScanWindow> = OnceLock::new();

#[cfg(any(windows, test))]
struct ScanWindow {
    start: std::time::Instant,
    deadline: std::time::Instant,
}

#[cfg(any(windows, test))]
impl ScanWindow {
    fn phase(&self, at: std::time::Instant) -> &'static str {
        if at < self.start {
            "before_scan"
        } else if at < self.deadline {
            "in_window"
        } else {
            "after_deadline"
        }
    }
}

#[cfg(windows)]
fn record(at: Instant, message: impl Into<String>) {
    TRACE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((at, message.into()));
}

#[cfg(windows)]
fn mark(message: impl Into<String>) {
    record(Instant::now(), message);
}

#[cfg(windows)]
fn address_text(address: u64) -> String {
    address.to_be_bytes()[2..]
        .iter()
        .map(|octet| format!("{octet:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(windows)]
fn main() -> ProbeResult<()> {
    let result = run();
    if let Some(window) = SCAN_WINDOW.get() {
        let mut rows = TRACE.lock().unwrap_or_else(PoisonError::into_inner);
        rows.sort_by_key(|(at, _)| *at);
        for (at, row) in rows.iter() {
            let ms = if *at < window.start {
                -window.start.duration_since(*at).as_secs_f64() * 1000.0
            } else {
                at.duration_since(window.start).as_secs_f64() * 1000.0
            };
            println!("{ms:9.3} ms  {:14}  {row}", window.phase(*at));
        }
    }
    result
}

#[cfg(windows)]
fn run() -> ProbeResult<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "combined".into());
    let window_ms = args.next().map(|value| value.parse::<u64>()).transpose()?;
    if !matches!(mode.as_str(), "idle" | "watcher" | "inquiry" | "combined")
        || args.next().is_some()
        || window_ms.is_some_and(|ms| !(1..=10_000).contains(&ms))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: windows_classic_probe [idle|watcher|inquiry|combined] [window-ms (1..=10000)]",
        )
        .into());
    }

    let radio = radio::Monitor::open()?;
    let watcher = if matches!(mode.as_str(), "watcher" | "combined") {
        Some(winrt::prepare()?)
    } else {
        None
    };
    let inquiry = if matches!(mode.as_str(), "inquiry" | "combined") {
        let handle = radio.clone_radio()?;
        // Start the thread before the deadline begins, then release it at scan start.
        let (start_tx, start_rx) = std::sync::mpsc::channel();
        thread::Builder::new()
            .name("classic-probe-inquiry".into())
            .spawn(move || {
                if start_rx.recv().is_ok() {
                    radio::inquire(handle);
                }
            })?;
        Some(start_tx)
    } else {
        None
    };

    let before_wall_sample = Instant::now();
    let unix_time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let start = Instant::now();
    let clock_sample_span_us = start.duration_since(before_wall_sample).as_micros();
    let deadline = start + Duration::from_millis(window_ms.unwrap_or(750));
    let _ = SCAN_WINDOW.set(ScanWindow { start, deadline });
    record(
        start,
        format!(
            "scan_start mode={mode} unix_epoch_us={} clock_sample_span_us={clock_sample_span_us}",
            unix_time.as_micros()
        ),
    );
    record(deadline, "scan_deadline");
    if let Some(inquiry) = inquiry {
        inquiry.send(())?;
    }
    if let Some(watcher) = &watcher {
        watcher.send(())?;
    }

    radio.pump_until(deadline);
    if let Some(watcher) = &watcher {
        mark("winrt_stop_requested");
        let _ = watcher.send(());
    }
    // Observe the batch and raw notifications after the simulated consumer deadline.
    radio.pump_until(deadline + Duration::from_secs(3));
    mark("capture_end");
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This probe requires Windows and a Bluetooth radio.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn scan_window_excludes_the_deadline_and_earlier_inventory() {
        let start = Instant::now();
        let window = ScanWindow {
            start,
            deadline: start + Duration::from_millis(750),
        };
        assert_eq!(
            window.phase(start - Duration::from_millis(1)),
            "before_scan"
        );
        assert_eq!(window.phase(start), "in_window");
        assert_eq!(
            window.phase(start + Duration::from_millis(749)),
            "in_window"
        );
        assert_eq!(window.phase(window.deadline), "after_deadline");
    }
}
