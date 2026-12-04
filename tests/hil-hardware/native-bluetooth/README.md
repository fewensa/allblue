# Native Bluetooth compatibility probes

Run these Rust probes from the **ALLBlue v0.2.5** release tag, which
includes the opt-in controlled BLE read and WinRT watcher APIs.
Record `git rev-parse HEAD` for each run. Use stable Rust and the default native
toolchain (Xcode Command Line Tools on macOS, MSVC Build Tools and Windows SDK
on Windows).

```sh
git fetch origin refs/tags/v0.2.5:refs/tags/v0.2.5
git switch --detach refs/tags/v0.2.5
git rev-parse HEAD
rustc -Vv
cargo build --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bins
```

The [hardware matrix](../README.md) remains the stream integrity and resource
test and includes Linux benches. The native timing commands below use macOS
or Windows. The matrix's Python SDK driver does not expose these opt-in Rust
operations.
Record the source SHA, host OS build, adapter model/driver, peer revision,
firmware SHA and trace source with each result. A successful command checks
what the application can observe. Keep the independent native trace with the
command log to establish native behavior.

## Checks without a radio

The hosted macOS and Windows Rust jobs execute the workspace regressions
and build the bench executables. These commands exercise the simulated
Apple callback state machine and the bench unit tests.

```sh
cargo test --manifest-path rust/Cargo.toml -p allblue-ble --test apple_events
cargo test --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- --help
```

On Windows, run the simulated WinRT completion boundary, Classic stop
fence, and timeline window tests with these commands.

```powershell
cargo test --manifest-path rust/Cargo.toml -p allblue-ble --lib windows_winrt::wait::tests
cargo test --manifest-path rust/Cargo.toml -p allblue-classic --lib windows_rfcomm
cargo test --manifest-path rust/Cargo.toml -p allblue-classic --lib backend::windows_discovery
cargo test --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bin windows_classic_probe
```

Label these results **simulated** or **build-only**. The following bench
commands require physical radios and peers.

## BLE on macOS and Windows

Flash the [Nordic IVT timing overlay](../firmware/nrf52-allblue-peer/README.md#native-timing-overlay)
to a dedicated nRF52840 DK or Dongle with Zephyr **4.1.0** and SDK **0.17.0**.
Grant the terminal's Rust process Bluetooth access. Set a unique fixture name
if multiple peers are visible. Run `ble-scan` with the fixture advertising and
copy the matching `id` string without the surrounding debug quotes. Use the ID
from the host that will run the test. Pair only when required. Reconnect for
each probe and capture both the peer console and central-side native or ATT
trace. Cut off any stalled command using a bench watchdog (30 seconds per BLE
probe). Run these commands from the repository root. After `ble-scan`, set
`BLE_ID='exact id from ble-scan'` in the macOS shell or
`$BLE_ID = 'exact id from ble-scan'` in PowerShell.

```sh
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-scan
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-deadline "$BLE_ID"
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-late-ack "$BLE_ID"
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-cancel "$BLE_ID"
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-disconnect "$BLE_ID"
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-backpressure "$BLE_ID"
```

On macOS, also run the subscribed-read probe.

```sh
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- apple-notify "$BLE_ID"
```

Save the central trace with the firmware
console log. Use an HCI/ATT capture (Apple PacketLogger on supported Mac
setups, Windows Bluetooth Virtual Sniffer, or an external sniffer) and
native callback timestamps where available. When correlating separate
clocks, record the shared event used for alignment and the timing uncertainty.
[Windows Bluetooth Virtual Sniffer](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/testing-btp-tools-btvs)

- **Acknowledged write deadline.** Show FF02 write A reaching the peer within
  250 ms and its ATT response held past 1 s. The caller must time out within
  500 ms with zero confirmed bytes and unknown delivery. B starts immediately
  on the same connection with a fresh 250 ms budget. Correlate B's application
  result with its native submission and its own acknowledgement. The probe
  sends C after the drain even if B failed. CoreBluetooth's same-characteristic
  slot and ATT serialization can prevent immediate B. In that case record the
  failed immediate recovery and C's result separately.
- **Late completion.** Write B (marker `ABH-E`) begins around 1100 ms, when A's
  native response is still withheld. The fixture rejects B with ATT Write Not
  Permitted. Show A's late native completion arriving while B is pending and B
  reporting its own rejection. Check for extra submissions and require C's
  echo on the same link. Some peers or OS stacks serialize ATT or WinRT may
  suppress A's callback after cancellation. A wire response alone does not
  prove callback isolation. When a real callback cannot be staged, use the
  existing Apple operation and WinRT wait tests as simulated evidence.
- **Cancellation and disconnect.** About 100 ms into a multi-packet write
  starting with A, the app cancels the write or closes the channel. Check
  that the peer had already received A and that no later chunk was submitted
  after that action. Require the writer to return `Cancelled` or
  `Disconnected` respectively within 500 ms. The cancel probe also checks
  same-link echo recovery after A drains. A separately timed physical link
  cut can use the existing hardware matrix controller for link-loss evidence.
- **Unacknowledged writes.** FF04 is a counted sink. The probe writes 512 KiB
  without response in chunked mode, bypassing IVT credits. Require native
  evidence of CoreBluetooth transmit readiness going false or a pending WinRT
  write operation while progress is stalled. Check bounded timeout, confirmed
  prefix, data that actually reached the peer, and same-link echo recovery.
  If the trace never shows backpressure, adjust the bench's link pacing and
  repeat. Report a trial without observed pressure as inconclusive. The
  separate `peer starvation` control tests IVT protocol credits.
- **Apple notifications and controlled reads.** In an exclusively owned
  CoreBluetooth connection, `begin_read_with_control` with no matcher should
  return `Unsupported` on subscribed FF01 without issuing a read. The fixture
  uses a two-byte reply starting with `R` and notifications starting with `N`.
  Check the first ATT Read Request, N1 while the
  request is pending, R1 after a 50 ms empty wait slice and before 1 s, and N2
  afterward. The application consumes N0, N1 and N2 once in order, and R1 only
  from the read handle. Confirm there were no FF01 CCCD disable/enable writes
  between subscription and the last notification. The probe waits through R2's
  250 ms operation deadline, cancels R3 after its in-flight notification,
  checks `Busy` until each identifiable late reply drains, and checks that
  each old handle retains `Timeout` or `Cancelled`. The next read must return
  only R4. Close during R5 should return `Disconnected`. Confirm the actual
  native request and late reply in the trace for each interrupted read.
  Record compatibility only for protocols that guarantee the same prefix
  separation. The untagged case remains explicitly unsupported.

## Classic on Windows

Use a dual-mode or BR/EDR Windows radio and the
[Classic SPP echo fixture](../firmware/usb-uart-loopback/README.md#bluetooth-classic).
Supply a real saved `DeviceInformation.Id()` for this peer on this Windows
adapter and the peer's legacy MAC address. Retain the saved ID through
pairing, unpairing and name changes. Run these commands in PowerShell.

```powershell
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-live $SavedId paired
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-live $SavedId unpaired
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-identity $SavedId $PeerMac
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-watch $SavedId paired initial
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-watch $SavedId unpaired initial
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- classic-watch $SavedId paired changes
```

The opt-in `classic-watch` uses the 750 ms WinRT watcher and records exact
IDs, pairing, provenance, callback entry, and application delivery time.
`initial` includes the initial inventory. `changes` suppresses it, so arrange
a name or pairing change to exercise the subsequent event path. Missing that
change within the short window leaves this trial inconclusive. Keep a quiet
cached control peer and compare its events with the trace. Inspect `Added`,
`Updated`, and `Removed` for stable IDs across pairing and name changes.
The host checks callback delivery before cutoff and no further callbacks
after `stop()`. Initial inventory and later changes can both describe cached
devices. The incremental API supplies neither SPP service validation nor
strict fresh inquiry provenance.

Use a single enabled Classic radio so both programs and the trace refer to
the same controller. The bundled `windows_classic_probe` captures the radio,
Win32 inquiry and WinRT identity timeline. First use the actual saved ID from
your application. If you have no saved ID, record `winrt_added_identity_ready`
from the timeline before later trials and label it as a newly captured ID.
Copy the exact `id` value and the MAC for the same peer, preserving case,
prefix, and separators. Run `combined 750`, `inquiry 750`, and `watcher 750`
as separate provider trials. The probe's `idle 4000` mode can collect
background radio notifications alongside the public watcher trial without
starting a competing inquiry.

```powershell
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bin windows_classic_probe -- combined 750
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bin windows_classic_probe -- inquiry 750
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bin windows_classic_probe -- watcher 750
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml --bin windows_classic_probe -- idle 4000
```

Run live scans with the matching pairing state. The paired trial applies the
public pairing filter. The unpaired trial admits unpaired sightings. Use a
visible unpaired control peer alongside the paired target to exercise the
filter, and pair the target before the identity probe. Capture BR/EDR HCI
with Bluetooth Virtual Sniffer or an independent
controller trace. Match the peer MAC on the same local radio in an Inquiry
Result, Inquiry Result with RSSI, or Extended Inquiry Result event. Align this
event with the provider's `scan_start` wall-clock sample or the public probe's
`inquiry_start` as appropriate. Record clock uncertainty, scan cache state, and
the provider ID availability or public sighting timestamp. Treat overlap
between the uncertainty interval and the 750 ms cutoff as inconclusive.
Require an eligible trial and public delivery of the exact WinRT ID and
pairing state before the cutoff. Repeat across scans and with a second
discoverable SPP candidate behind a slow or unresolvable candidate. An eligible
second peer can be passed as the target ID. For native stop evidence confirm
with provider instrumentation that callbacks cease after stop, including when
native inquiry finishes later. The public probe checks the watcher's close
result.

Run the identity check even if live-only returns Unsupported. It requires
byte-for-byte echo by both saved ID and legacy MAC and checks the paired
snapshot's ID. Report connection evidence separately if the snapshot check
fails. The strict live-only `classic-live` probe returns `Unsupported`, and the default
paired snapshot uses MAC IDs. Record these baseline observations separately
from the saved-ID and MAC RFCOMM echoes. A radio-in-range or WinRT callback
by itself cannot prove a fresh inquiry response.

## Result to record for each trial

| Field | Record |
| --- | --- |
| Version and setup | Source SHA, command and exit status, OS version/build, adapter and driver, peer model and firmware SHA |
| Peer identity | BLE discovery ID or Classic MAC and verbatim WinRT ID, how the ID was obtained, pairing and cache state |
| Timing | Operation start, callback or HCI observation, application delivery, cutoff, and clock alignment uncertainty |
| BLE | ATT handle and markers, native submission and callback order, status, confirmed prefix and peer bytes, CCCD changes and end-of-run connection state |
| Classic | Inquiry result for the peer MAC on the test radio, ID availability, watch delivery and stop timestamps, both RFCOMM echo outcomes, snapshot ID |
| Evidence | Host output, firmware console, trace file and tool/version, and the result for each case as passed, failed, or inconclusive |
