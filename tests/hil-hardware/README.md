# ALLBlue real-hardware compatibility

Each run tests one chipset, transport, OS and architecture. The
[matrix catalog](matrix.json) lists the supported combinations, representative
USB IDs and transport-specific bench probes. An absent OS entry means there is
no applicable backend in the catalog.

## Run without hardware

Use Python 3.11 or later. On Linux, run the real PTY loopback and its self-tests.

```sh
python3 scripts/run-hil-matrix.py --simulate-pty --output-json /tmp/hil.json --output-md /tmp/hil.md
python3 tests/hil-hardware/test_hil_matrix.py
```

The PTY uses two real file descriptors with raw line settings. The disconnect
test closes the peer's master after receiving a known prefix while the slave
has a read and a multi-chunk write in progress. Reports identify this run as
`simulate-pty`.

## Run on a bench

Wire a [USB, serial or Classic fixture](firmware/usb-uart-loopback/README.md),
or flash the [Nordic BLE peer](firmware/nrf52-allblue-peer/README.md). Plug in
one matching device or use a selector that identifies the intended unit
uniquely. The desktop driver calls ALLBlue discovery and channel APIs on
Windows, macOS and Linux. Install the Python SDK and use a native library built
from the revision under test. For a source checkout, set `PYTHONPATH` to
`python/allblue/src` and `ALLBLUE_LIB_DIR` to the directory containing the
corresponding native library. Python `cffi` is required for hardware runs.

```sh
python3 scripts/run-hil-matrix.py \
  --transport serial --chipset FT232R --device-path /dev/ttyUSB0 \
  --endpoint-options '{"baud_rate": 921600}' \
  --fixture-command '["/opt/allblue-bench/toggle-and-count", "slot-1"]' \
  --output-json /tmp/hil.json --output-md /tmp/hil.md
```

For USB, `--vid-pid 1234:5678` also works as a selector when the device is
unique. Use the complete discovery ID if identical VID:PID units are attached.
`--endpoint-options` accepts the endpoint fields from the Python SDK, including
USB `configuration_value`, `alternate_setting`, `detach_kernel_driver` and
`backend`, BLE `profile` and GATT UUIDs, serial line settings, or Classic
`spp_uuid` and `mfi_protocol`. Supply enum values by name, such as
`"LIBUSB"`, `"WITH_RESPONSE"` or `"RTS_CTS"`. Use a binary-transparent 8-bit
configuration for the four stream stages and make additional line-setting and
control-transfer probes using the wiring guide.

### Fixture command

Configure the helper for the physical port, RF switch or peer power relay.
The runner executes the JSON argument array directly. One JSON request arrives
on stdin with `transport`, `chipset`, `device_path`, `vid_pid`,
`endpoint_options` and `action`. Exit successfully and return one JSON object
on stdout. Send diagnostics to stderr.

| Action | Fixture operation | Result |
| --- | --- | --- |
| `prepare` | Read `write_size`, arm capture and leave the link connected. The fault write repeats bytes 00 through FF. | `{}` |
| `cut` | Wait for a captured nonzero prefix, then cut the link before the write completes. Take the timestamp immediately before triggering the cut. | `{"cut_monotonic_ns": 123, "bytes_written": 256}` |
| `restore` | Restore power/link and make the same peer discoverable. This action must also work if preparation or cutting fails. | `{}` |

Use the host's `time.perf_counter_ns()` clock for the cut timestamp. Compute
`bytes_written` independently at the driver's confirmation boundary, using a
bus trace or fixture capture that accounts for device and OS queuing. A UART
pin capture counts only bytes sent on the wire, so use it as the count oracle
only when the fixture can establish there are no additional acknowledged bytes
queued. The runner compares the fixture count with ALLBlue's
`allblue_channel_write_report` count. Record the fixture and capture method with
the results.

### Mobile and browser benches

Use `--platform Android|iOS|Web --arch <target-arch> --adapter module:factory`
and put the bench's module on `PYTHONPATH`. The built-in desktop adapter runs
locally. Mobile and browser cells require a bench adapter connected to the
target SDK, such as an instrumented Android/iOS test app or a Chromium session
with access granted to the test device. Run discovery and I/O in that SDK.
The controller stays on the bench host and verifies the same frames, state
changes and fault deadlines.

The adapter factory receives the parsed options and returns an object with
`platform`, optional `arch`, and `vid_pid` attributes and the following methods.

- `open()` returns a context manager that discovers the selected peer, opens an
  SDK channel and closes it on exit.
- `prepare_fault(channel, size)`, `cut(channel, timeout)` and
  `restore(timeout)` control the same physical fixture. `cut` returns
  `scenarios.Cut(timestamp_ns, bytes_written)` on the controller's clock.
- `resources()` returns the target process's open FD or handle count and
  current resident memory in KiB. Sample the target app or selected browser
  processes consistently.
- The channel implements `write(bytes) -> int`, `read_exact(length, timeout)`,
  `watch()` and `watch_state()`. The two watch methods return context managers
  yielding subscriptions with `get(timeout)`. The data subscription returns
  byte chunks, and the state subscription returns state names including
  `Disconnected`. Empty reads or watches at their deadline raise built-in
  `TimeoutError`. A disconnected read raises `scenarios.Disconnected()`,
  and a disconnected write raises `scenarios.Disconnected(bytes_written)`.
  The operations must support concurrent reads, writes and state delivery.

## Stages and report

| Stage | Pass condition |
| --- | --- |
| Integrity | Both read tracks receive sequence-matched frames from 1 byte to 256 KiB with valid CRC-32 and exact payloads, including every octet. |
| Disconnect | The state watch, blocked read and blocked write wake within the cut budget. The write fails with `Disconnected` and its partial progress matches the independent count. |
| Reconnect | After restore and one warm-up, 100 discover/open/exchange/close cycles stay within the FD/handle and current RSS budgets. |
| Soak | A bounded four-frame window streams 10 MiB by default. Both consumers independently verify every frame, with no gaps, duplicates or trailing data. |

Frames carry a 16-byte network-order header (`ABH1`, 32-bit sequence, payload
length, payload CRC-32) followed by deterministic binary payload. Throughput is
payload KiB per second across the link. p50/p95/p99 are nearest-rank times from
initiating a frame write until both tracks have received and validated it.
The JSON report includes per-stage status, identity, cut timing and resource
drift. Markdown contains a readable summary. A failed stage produces a
nonzero exit code and a failure report. Beyond the four stream stages, record
the chipset-specific matrix probes with their fixture settings and evidence.
If a low-speed link needs longer than the default 30-minute stage deadline,
adjust `--stage-timeout`; keep the target soak volume and reconnect count in
reports used for compatibility.

## Run from GitHub Actions

Register a dedicated self-hosted runner with the bench label and Python on
`PATH`. Configure its SDK and export `HIL_FIXTURE_COMMAND` to the runner
process. Optional runner environment variables are `HIL_ENDPOINT_OPTIONS`,
`HIL_ADAPTER`, `HIL_PLATFORM`, `HIL_ARCH` and `HIL_VID_PID`.

Dispatch **Real hardware bench** with the label, transport, chipset, device
selector, soak bytes and reconnect cycles. The workflow writes the Markdown
report to the job summary and uploads both reports, including available reports
on failures.

## Native Bluetooth timing

Use the [Rust Bluetooth probes](native-bluetooth/README.md) with the opt-in
Nordic timing overlay and a Windows Classic echo peer. They check the
operation-specific contracts alongside the matrix's stream test.

For Flutter and MiniApp printer credit, size and readiness measurements, follow the
[physical IVT FF03 procedure](ivt-ff03.md).

## Two identical Windows USB interfaces

Use two approved bidirectional fixtures that return different known replies to
the same probe, with equal VID/PID and absent or duplicate serial numbers.
Label A and B at the bench. Capture each unit's independent traffic or output.
Record the SDK and native DLL versions and hashes, Windows build, driver and
interface from Device Manager, and whether the SDK was installed from a release
or built from source.

List the discovery IDs from the Python installation under test. Keep their
complete values, including any composite interface component.

```powershell
python -c "import allblue; print([d.id for d in allblue.devices(allblue.Transport.USB)])"
python tests/hil-hardware/usb_pair.py --id-a $idA --id-b $idB --probe $probeHex --reply-a $replyAHex --reply-b $replyBHex --backend AUTO
```

The probe records A's actual reply and closes it. At the prompt, unplug only
A. The probe waits until A disappears while B stays present, tries the retained
A endpoint, then opens B's own endpoint and checks its reply. Keep the JSON
lines and the peer traces showing that B received no output during the stale
open. Repeat with WINUSB or USBPRINT where the driver supports it. Record the
observed driver separately from the requested backend. For a write-only
printer, collect separately identifiable physical printouts and both peer
observations for the same sequence. Queue names and logical port associations
require separate device evidence.
