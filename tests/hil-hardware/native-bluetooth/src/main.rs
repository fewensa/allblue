mod ble;
#[cfg(windows)]
mod classic;

use std::time::{SystemTime, UNIX_EPOCH};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
ble-scan
ble-deadline <ble-id>
ble-late-ack <ble-id>
ble-cancel <ble-id>
ble-disconnect <ble-id>
ble-backpressure <ble-id>
apple-notify <ble-id>
classic-live <saved-winrt-id> <paired|unpaired>
classic-watch <saved-winrt-id> <paired|unpaired> <initial|changes>
classic-identity <saved-winrt-id> <peer-mac>";

fn utc_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

fn run(args: &[String]) -> Result {
    match args {
        [probe] if probe == "ble-scan" => ble::scan(),
        [probe, id]
            if matches!(
                probe.as_str(),
                "ble-deadline"
                    | "ble-late-ack"
                    | "ble-cancel"
                    | "ble-disconnect"
                    | "ble-backpressure"
                    | "apple-notify"
            ) =>
        {
            ble::run(probe, id)
        }
        #[cfg(windows)]
        [probe, id, pairing] if probe == "classic-live" => classic::live(id, pairing),
        #[cfg(windows)]
        [probe, id, pairing, phase] if probe == "classic-watch" => {
            classic::watch(id, pairing, phase)
        }
        #[cfg(windows)]
        [probe, id, mac] if probe == "classic-identity" => classic::identity(id, mac),
        _ => Err("Invalid probe, arguments, or operating system; see --help".into()),
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!("{USAGE}");
        return std::process::ExitCode::SUCCESS;
    }
    println!(
        "probe={} host_os={} arch={} utc_ms={}",
        args[0],
        std::env::consts::OS,
        std::env::consts::ARCH,
        utc_ms()
    );
    match run(&args) {
        Ok(()) => {
            println!("Host checks passed. Correlate with independent bench trace before recording native acceptance.");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Probe failed: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
