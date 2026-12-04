# Physical IVT FF03 bench

Use a paired test handset or Windows PC and one identified peripheral. Record one receipt per **runtime × host × peer × case**. Run Flutter on Android (BluetoothGatt), iOS (CoreBluetooth) and Windows (WinRT), and the shipping MiniApp host on Android and iOS. Use the Nordic reference and the target printer on each. Record the printer firmware and approved print-job bytes. Each OS supplies its own discovery ID.

## Prepare and exercise the peer

1. Build the [default Nordic IVT image](firmware/nrf52-allblue-peer/README.md) and attach its serial console. Start an ATT capture (host Bluetooth snoop, PacketLogger, Windows Bluetooth trace with decoded ATT, or a BLE sniffer). Enable host callbacks/timestamps where available. Start capture **before opening** to include both CCCDs and the first credit and size frames.
2. Run a small binary payload, then sustained traffic longer than the initial credit window. Use a known byte sequence on the reference. For a printer, use an approved job and record its hash and byte length. Record actual FF02 lengths and values in order, and FF03 values as raw hex.
3. On the reference, use `peer mtu 64` during transfer and `peer mtu 0` to restore. Compare each `02 lo hi` against the ATT MTU, observed maximum write payload and subsequent ATT value lengths. Where supported, run at ATT MTU 23, 247 and 512. The Nordic firmware defines the field as a payload cap. Establish the printer's units separately. Record the first effective limit and first packet if the printer omits a size announcement.
4. Use `peer starvation 1` before connecting to withhold initial credits. Also enable starvation **after initial credits** and exhaust those credits. With fallback disabled, confirm timeout and the exact delivered prefix. Reconnect and repeat with fallback enabled, comparing the actual suffix and whole transcript for duplication. On a separate normal-credit run, use `peer starvation 0` during the wait to exercise replenishment. Restore normal mode between runs.
5. Collect `peer stats` before disconnect, FF01 echoed bytes where present, and the printer's independent output/receipt. An FF02 host success callback establishes host acceptance at that API. Count peer-confirmed bytes from peer/ATT evidence. Record any missing source explicitly.

## Flutter

Use the [public Dart workload](../../dart/packages/allblue_ble/example/ivt_workload.dart) in a physical Flutter bench app linked to the native libraries built from the same commit. Android requires the Flutter host plugin and Bluetooth grants, iOS requires the Bluetooth usage description and permission, and Windows requires a Bluetooth LE adapter. The app supplies the discovered device ID, case payload and stall policy. Pass a recorder that writes each event as JSON Lines.

In the configured bench app, copy the workload into `lib/ivt_workload.dart` and use this entrypoint as `lib/ivt_bench.dart`. The app needs the current `allblue_core` dependency, packaged native libraries, and the Android plugin when applicable.

```dart
import 'dart:convert';
import 'package:flutter/widgets.dart';
import 'ivt_workload.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  const id = String.fromEnvironment('BLE_ID');
  final payload = base64Decode(const String.fromEnvironment('PAYLOAD_BASE64'));
  if (id.isEmpty || payload.isEmpty) throw ArgumentError('Supply BLE_ID and PAYLOAD_BASE64');
  await runIvtWorkload(
    deviceId: id, payload: payload,
    stallTimeout: const Duration(milliseconds: int.fromEnvironment('STALL_MS', defaultValue: 3000)),
    fallback: const bool.fromEnvironment('FALLBACK'),
    record: (event) => print(jsonEncode(event)),
  );
}
```

```sh
flutter devices
flutter run -d "$FLUTTER_TARGET" -t lib/ivt_bench.dart --dart-define="BLE_ID=$BLE_ID" \
  --dart-define="PAYLOAD_BASE64=$PAYLOAD_BASE64" --dart-define=STALL_MS=3000 --dart-define=FALLBACK=false
```

For large jobs, load the approved payload from an app asset in the entrypoint. The workload attaches its packet observer after open. Use the external capture for startup FF03, OS-level write readiness, and actual ATT frames. Retain the reported selected write property and payload limits beside that capture.

## MiniApp

Bundle [ivt-workload.mjs](../../ts/packages/miniapp/example/ivt-workload.mjs) in the physical MiniApp with the current `@allbluex/miniapp` package. Run this in the bench page on each phone. Supply the actual host API, the device ID discovered by that app, and the case payload.

```js
await runMiniAppIvt({
  api: wx, platform, deviceId, payload: casePayload,
  writeStallTimeoutMs: 3000, ivtFallbackOnCreditTimeout: fallback,
  record: event => console.log(JSON.stringify(event)),
});
```

The workload attaches the FF03 listener before open, records each FF02 submission and the first callback or promise settlement, and logs elapsed time and UTC. A bench can supply `beforeWrite` to synchronize with the operator after subscription. Correlate each submission with the independent ATT capture and peer receipt. Record whether the specific host provides a separate no-response readiness event and its timing.

## Receipt and readiness control

Keep the commit, OS/SDK/host versions, adapter and firmware, peer profile, write property, case and configuration, payload hash/length, start/end timestamps, returned error or success, ATT MTU, OS maximum payload, FF03/credit transitions, FF02 payload lengths/bytes, host completions, peer byte count, and paths to the redacted trace and peer log. Compare expected bytes to received bytes, including any suffix at the stall boundary. Preserve unavailable measurements as unknown.

The [native timing overlay](native-bluetooth/README.md) has a separate FF04 unacknowledged sink. Run the following on an equipped macOS or WinRT bench and keep that receipt distinct from the printer and FF03 runs.

```sh
cargo run --manifest-path tests/hil-hardware/native-bluetooth/Cargo.toml -- ble-backpressure "$BLE_ID"
```

The general repository hardware workflow requires a registered self-hosted runner and a wired device. For the Nordic BLE matrix cell use `gh workflow run hil-hardware.yml -f runner_label=allblue-hil -f transport=ble -f chipset='nRF52840 DK' -f device_path="$BLE_ID"`. Its generic traffic scenarios supplement the app-specific receipts above.
