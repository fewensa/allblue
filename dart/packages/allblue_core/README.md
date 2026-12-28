![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_core

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.2.0-0a7ea4.svg)](https://pub.dev/packages/allblue_core)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Ocean Core (Dart FFI Runtime, Native Assets & Models)**: Zero-jank Worker-Isolate `dart:ffi` runtime, SHA-256 verified `hook/build.dart` binary resolver, unified channel/endpoint models, and hardware-free loopback harness for ALLBlue.

`allblue_core` is the pure-Dart foundation of the ALLBlue byte-stream SDK (zero dependency on the `flutter` SDK). It binds the compact C11 `liballblue` engine on native platforms, defines the canonical `ALLBlue`, `ALLBlueChannel`, `ALLBlueDevice`, and `ALLBlueEndpoint` contracts, and provides `CustomLoopbackChannel` for deterministic CI testing without physical hardware.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ | — |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | — | ✅ | ✅ | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ | — |

The matrix shows the transports available through compatible drivers using these shared contracts. Install the driver for the target platform.

---

## When to Install `allblue_core` Directly

- **Protocol & Framing Libraries**: Depend only on `allblue_core` when authoring pure-Dart device drivers (printers, scales, industrial controllers, telemetry parsers) that accept an `ALLBlueChannel` without pulling in Flutter platform plugins.
- **Single-Transport Flutter Apps**: Pair `allblue_core` with a single transport plugin — such as [`allblue_ble`](https://pub.dev/packages/allblue_ble), [`allblue_classic`](https://pub.dev/packages/allblue_classic), [`allblue_usb`](https://pub.dev/packages/allblue_usb), or [`allblue_serial`](https://pub.dev/packages/allblue_serial) — so unused Android/iOS manifest entries are never merged into your app.
- **Pure-Dart CLI & Server Tools**: Use `allblue_core` directly on Windows, macOS, and Linux in `dart run` or `dart compile exe` binaries.
- *(Want every transport + automatic Flutter Web WASM wiring in one dependency? Install [`allblue`](https://pub.dev/packages/allblue) instead. Need discrete HID reports? Install standalone [`allblue_hid`](https://pub.dev/packages/allblue_hid).)*

```sh
dart pub add allblue_core
```

---

## Worker-Isolate & Doorbell FFI Architecture

Blocking I/O runs on worker isolates. Native producers post copied messages through the VM's `NativeApi.postCObject` entry point, not through isolate-owned code. Each registration supplies its own port and VM entry point, so restarting an isolate requires no global API initialization. Rejected posts retire the subscription on a separate thread after native callbacks drain. Idle subscriptions receive a periodic liveness probe.

```text
  Caller / UI Isolate                       Native Engine (liballblue C11 ABI)
  -------------------                       ----------------------------------
  ALLBlue.open / write / readExact  ------> Worker Isolate (blocking C calls off-UI)
                                                       |
  ch.watch() (Stream<Uint8List>)    <------ Native port doorbell
                                            + allblue_watcher_try_read (Track A queue)
                                                       |
  ALLBlue.discover()                <------ Native port doorbell
                                            + allblue_discover_watcher_try_next
                                            (cancel -> allblue_discover_watcher_close)
                                                       |
  CustomFlowConfig.parsePacket      <-----> Copied hardware frame and deferred reply
                                            (loopback injection stays synchronous)
```

---

## Core Public API

A channel exposes the first observed disconnect cause, including after cleanup.

```dart
final channel = await ALLBlue.open(endpoint);
final subscription = channel.watchState().listen((state) {
  if (state == ConnectionState.disconnected) {
    showDisconnectReason(channel.disconnectReason!);
  }
});
try {
  await channel.write(command);
} finally {
  await channel.close();
  await subscription.cancel();
}
```

An individual write can report its final outcome and the observed whole-call
submission. Keep the pending future while the UI exposes a cancel action.

```dart
final pending = channel.writeReport(payload, onSubmitted: showSubmitted);
// In the Cancel button handler: await channel.cancelWrites();
final report = await pending;
showWriteProgress(report.outcome, report.confirmation, report.confirmedBytes,
    report.submittedUnknownBytes, report.unsubmittedBytes);
```

The cutoff includes writes queued on this channel at the instant of cancellation.
A new write has its own admission. The report states the backend's confirmation
level. A null submitted-unknown count means that the host could not observe
submission. A `sendDone` option controls whether the caller waits
for the last packet of that write. Use `onSubmitted` for the whole-call
submission milestone when the backend observes it, and await the report for the
final result. Printer application completion requires a device-level response.

### Caller-provided connections

Implement `CustomDriver` on the isolate that owns the connection. Flutter,
desktop Dart and Dart Web use the same public endpoint. A driver selects
stream or datagram framing and exposes the host's write confirmation level.
Use `sink.packet` to preserve a complete datagram, sender address or GATT
notification source. Implement `CustomGattDriver` to expose `BleChannel`.

```dart
final channel = await ALLBlue.open(CustomEndpoint(driver: existingDriver));
try {
  await channel.write(command);
} finally {
  await channel.close();
}
```

The default is borrowed. Closing the channel invalidates that attachment's
sink, cancels pending operations and calls `detach(sink)`. The application can
attach the driver again after cleanup. With `ownership: DriverOwnership.transferred`,
ownership passes immediately before the first `attach`, after argument
validation. ALLBlue detaches even after partial attach failure and calls
`driver.close()` exactly once for a transferred driver. Borrowed drivers can
signal a safe, transient acquisition failure with `TransientOpenFailure` when
the caller supplies an open retry policy.

During a write, drivers that observe submission call `operation.submitted()`
at host submission and return the confirmed byte count. Drivers can await
`operation.cancelled` to interrupt backpressure or a safely cancellable host
operation. A driver with an opaque submission boundary sets
`observesSubmission` to false. The [runnable UDP example](example/custom_udp.dart)
adapts an existing Dart socket and sends one complete loopback datagram.

### 1. Entrypoint, Runtime & Unified Device Envelope

```dart
import 'package:allblue_core/allblue_core.dart';

// Global 3-method entrypoint (+ runtime injection hook for Web or mock drivers)
final List<ALLBlueDevice> list = await ALLBlue.devices(
  transport: Transport.usb,
  filter: (device) => device.detail is UsbDetail,
);

final Stream<ALLBlueDevice> live = ALLBlue.discover(
  transport: Transport.all,
  filter: (device) => device.name != null,
  queueCapacity: 256,
);

// Every ALLBlueDevice carries id, name, transport, sealed detail, and toEndpoint()
if (list.isNotEmpty) {
  final ALLBlueEndpoint endpoint = list.first.toEndpoint();
  final ALLBlueChannel ch = await ALLBlue.open(endpoint);
  await ch.close();
}
```

| Model / Enum | Variants / Fields |
| :--- | :--- |
| `Transport` | `all (0)`, `ble (1)`, `classic (2)`, `usb (3)`, `serial (4)` |
| `ConnectionState` | `connecting (0)`, `connected (1)`, `disconnecting (2)`, `disconnected (3)` |
| `WriteMode` | `defaultMode (0)`, `singlePacket (1)`, `chunked (2)`, `ivtFf03 (3)`, `customFlow (1000)` |
| `DeviceDetail` *(sealed)* | `BleDetail` (`rssi`, `connectable`, `serviceUuids`, `manufacturerData`) · `ClassicDetail` (`paired`, `rssi`, `sppUuids`, `mfiProtocols`) · `UsbDetail` (`vid`, `pid`, `serialNumber`, `interfaceNumber`) · `SerialDetail` (`path`, `vid`, `pid`, `serialNumber`) |
| `ALLBlueEndpoint` *(sealed)* | `BleEndpoint` · `ClassicEndpoint` · `UsbEndpoint` · `SerialEndpoint` (all share `ringCapacity = 0`) |
| `Options Enums` | `BleProfile` (`auto`, `ivtFf00`, `fscUart`, `custom`) · `UsbBackend` (`auto`, `usbPrint`, `winUsb`, `libusb`) · `SerialParity` (`none`, `odd`, `even`) · `SerialStopBits` (`one`, `two`) · `SerialFlowControl` (`none`, `rtsCts`, `xonXoff`) |

### 2. `ALLBlueChannel` & Pluggable `CustomFlowConfig`

```dart
import 'dart:typed_data';
import 'package:allblue_core/allblue_core.dart';

Future<void> runProtocol(ALLBlueChannel ch, Uint8List frame) async {
  // Install a custom flow-control parser (or pass null to uninstall)
  await ch.setCustomFlow(CustomFlowConfig(
    initialCredits: 4,
    initialMtu: 180,
    parsePacket: (Uint8List pkt) {
      if (pkt.length >= 4 && pkt[0] == 0xA5) {
        return FlowDecision(
          creditDelta: pkt[1],
          newMtu: pkt[2] | (pkt[3] << 8),
        );
      }
      return const FlowDecision();
    },
  ));

  // Track A push watcher never steals bytes from Track B readExact()
  final sub = ch.watch(queueCapacity: 65536).listen((chunk) {});
  final stateSub = ch.watchState().listen((ConnectionState s) {});

  await ch.clearReadBuffer();
  await ch.write(frame, mode: WriteMode.customFlow);
  final reply = await ch.readExact(4, timeout: const Duration(seconds: 2));
  final trailing = await ch.tryRead(maxBytes: 256);

  await sub.cancel();
  await stateSub.cancel();
  await ch.close();
  print('Reply: $reply, trailing: ${trailing.length} B');
}
```

### 3. Hardware-Free Testing (`CustomLoopbackChannel`)

On `dart:ffi` platforms, `CustomLoopbackChannel` opens a real native `allblue_channel_t` via `allblue_open_custom` so unit tests exercise genuine Rust ring buffers, Broadcast-Tee isolation, MTU slicing, backpressure, and `CustomFlow` credit accounting without hardware:

```dart
import 'dart:typed_data';
import 'package:allblue_core/allblue_core.dart';

Future<void> testLoopback() async {
  final loop = await CustomLoopbackChannel.open(
    maxPacketSize: 20,
    ringCapacity: 65536,
    writeMode: WriteMode.chunked,
    echoWrites: false,
    initialWriteReady: true,
  );

  final watched = <Uint8List>[];
  final sub = loop.watch().listen(watched.add);

  // Slice 50 bytes into [20, 20, 10] outbound packets automatically
  await loop.write(Uint8List(50));
  assert(loop.recordedWrites.length == 3);

  // Inject inbound bytes and verify Track A + Track B both receive 100% of data
  loop.pushData(Uint8List.fromList([0xDE, 0xAD, 0xBE, 0xEF]));
  final exact = await loop.readExact(4);
  assert(exact.length == 4 && watched.isNotEmpty);

  await sub.cancel();
  await loop.close();
}
```

---

## Sealed `ALLBlueException` Hierarchy

All native `allblue_status_t` failures translate into exhaustive Dart 3 `sealed` exceptions:

| C Status | `ErrorCode` | Typed Dart Exception |
| :---: | :--- | :--- |
| `-1` | `ErrorCode.invalidArg` | `ALLBlueInvalidArgException` |
| `-2` | `ErrorCode.notFound` | `ALLBlueNotFoundException` |
| `-3` | `ErrorCode.permission` | `ALLBluePermissionException` |
| `-4` | `ErrorCode.timeout` | `ALLBlueTimeoutException` |
| `-5` | `ErrorCode.disconnected` | `ALLBlueDisconnectedException` |
| `-6` | `ErrorCode.packetTooBig` | `ALLBluePacketTooBigException` |
| `-7` | `ErrorCode.unsupported` | `ALLBlueUnsupportedException` |
| `-8` | `ErrorCode.busy` | `ALLBlueBusyException` |
| `-9` | `ErrorCode.io` | `ALLBlueIoException` |
| `-10` | `ErrorCode.internal` | `ALLBlueInternalException` |

---

## Native Assets Build Hook (`hook/build.dart`)

`allblue_core` bundles `liballblue` automatically during `dart run`, `dart test`, and `flutter build` using a 4-step SHA-256 verified resolver (`NativeBinaryResolver`). Override behavior via environment variables or `--define=KEY=VALUE`:

| Variable | Priority & Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | **Step 1**: Uses local `liballblue.so` / `liballblue.dylib` / `allblue.dll` from this directory directly. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | **Step 2**: Invokes `cargo build -p allblue-ffi --profile release-ffi` from a monorepo checkout. |
| `ALLBLUE_CACHE_DIR` | **Step 3**: Overrides the local SHA-256 verified cache root (`~/.cache/allblue`, `~/Library/Caches/allblue`, or `%LOCALAPPDATA%\allblue\cache`). |
| `ALLBLUE_MIRROR_URL` | **Step 4**: Overrides `https://github.com/fewensa/allblue/releases/download` when downloading pinned archives. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; throws `OfflineCacheMissException` if Steps 1–3 do not resolve. |

On iOS and macOS, the hook verifies the release XCFramework, selects the SDK slice, and bundles its native code with the app.

On HarmonyOS NEXT (OHOS), `allblue_flutter` stages the pinned native libraries
through hvigor. The Dart build hook skips OHOS because the staged `liballblue.so`
already contains the Dart callbacks. If the toolchain reports Linux and supplies
no identifiable OHOS compiler, set `ALLBLUE_TARGET_OS` in the app's
`pubspec.yaml`:

```yaml
hooks:
  user_defines:
    allblue_core:
      ALLBLUE_TARGET_OS: ohos
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

## Selecting a native profile

Use hook settings in the app's `pubspec.yaml`:

```yaml
hooks:
  user_defines:
    allblue_core:
      ALLBLUE_NATIVE_PROFILE: wireless  # full (default), wireless, bluetooth, net
```

The hook also accepts the `ALLBLUE_NATIVE_PROFILE` environment variable when
the build tool forwards it. Android ARM and iOS use the smallest matching
archive with a pinned checksum. The full profile remains the default.
[Native distribution profiles](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md)
