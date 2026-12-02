![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_serial

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.1.0-0a7ea4.svg)](https://pub.dev/packages/allblue_serial)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Electric Eel (Desktop TTY/COM, Android USB-UART & Web Serial)**: 8-bit clean binary UART and USB-Serial square-wave streams across Windows (`OVERLAPPED` `COMx`), Linux (`termios2` `BOTHER`), macOS (`IOSerialBSDClient` `/dev/cu.*`), rootless Android OTG (`CDC-ACM` / `FTDI` / `CP210x` / `CH34x`), and Flutter Web (`navigator.serial`).

`allblue_serial` is the modular Serial / UART transport package for ALLBlue. Install `allblue_serial` directly when interfacing with RS-232 / RS-485 bridges, microcontroller bootloaders, scales, CNC controllers, or industrial Modbus buses without pulling Bluetooth permissions into your app. *(For multi-transport apps or bundled Web WASM assets, install [`allblue`](https://pub.dev/packages/allblue) instead.)*

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Native TTY / COM (`termios` / `OVERLAPPED` `COMx`) | — | — | ✅ | ✅ | ✅ | — |
| Android USB-Serial OTG (`CDC` / `FTDI` / `CP210x` / `CH340`) | ✅ | — | — | — | — | — |
| Web Serial (`navigator.serial` + WASM) | — | — | — | — | — | ✅ |
| Custom Baud / Parity / Flow Control | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `devices` / `discover` | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `open` / `close` | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `watch` + `readExact` (Broadcast-Tee) | ✅ | — | ✅ | ✅ | ✅ | ✅ |

---

## Installation

```sh
flutter pub add allblue_serial
# Pure Dart CLI / embedded Linux daemon:
dart pub add allblue_serial
```

`allblue_serial` depends on [`allblue_core`](https://pub.dev/packages/allblue_core) and re-exports `SerialEndpoint`, `SerialDetail`, `SerialParity`, `SerialStopBits`, `SerialFlowControl`, `ALLBlueChannel`, `ALLBlueDevice`, `WriteMode`, and `ALLBlueException` from `package:allblue_serial/allblue_serial.dart`.

---

## Binary UART Architecture Across Platforms

```text
  ALLBlueSerial.open(SerialEndpoint(path, baudRate, dataBits, parity, stopBits, flowControl))
         |
         +--> Windows : \\.\COMx exclusive open + DCB (arbitrary integer baud) + dual-event OVERLAPPED
         +--> Linux   : O_NONBLOCK + TIOCEXCL + cfmakeraw + termios2 BOTHER custom baud + poll()
         +--> macOS   : /dev/cu.* callout port + TIOCEXCL + cfmakeraw + IOSSIOSPEED + poll()
         +--> Android : User-space USB-Serial over androidFd (CDC-ACM, FTDI 2-byte header strip,
         |              Silicon Labs CP210x, WCH CH340/CH341 — zero kernel root required)
         +--> Web     : navigator.serial + SerialWasmChannel (allblue_wasm.wasm Broadcast-Tee)
```

---

## Quick Start

### 1. Enumerate Serial Ports & Run Concurrent Wire-Tap + Framed Reads

```dart
import 'dart:typed_data';
import 'package:allblue_serial/allblue_serial.dart';

Future<void> queryUartController() async {
  // 1. Snapshot attached UART / USB-Serial ports (optionally filter by USB bridge VID)
  final ports = await ALLBlueSerial.devices(
    filter: (d) =>
        d.detail is SerialDetail &&
        ((d.detail as SerialDetail).vid == 0x0403 || d.id.isNotEmpty),
  );
  if (ports.isEmpty) return;

  // 2. Open 115200 8N1 with hardware RTS/CTS flow control
  final uart = await ALLBlueSerial.open(SerialEndpoint(
    path: ports.first.id, // e.g. 'COM3', '/dev/ttyUSB0', '/dev/cu.usbserial-110'
    baudRate: 115200,
    dataBits: 8,
    parity: SerialParity.none,
    stopBits: SerialStopBits.one,
    flowControl: SerialFlowControl.rtsCts,
    ringCapacity: 65536,
  ));

  // 3. Track A background wire-tap logs all raw RX bytes without stealing from Track B
  final tap = uart.watch().listen((chunk) {
    print('UART RX monitor: ${chunk.length} B');
  });

  try {
    await uart.clearReadBuffer();
    await uart.write(Uint8List.fromList([0x02, 0x53, 0x54, 0x41, 0x54, 0x03]));
    final frame = await uart.readExact(8, timeout: const Duration(seconds: 2));
    print('Controller response: $frame');
  } finally {
    await tap.cancel();
    await uart.close();
  }
}
```

### 2. Rootless Android OTG USB-Serial Handoff (`androidFd`)

```dart
import 'package:allblue_serial/allblue_serial.dart';

Future<void> openAndroidUsbSerial({
  required int authorizedUsbFd,
  required int vid,
  required int pid,
}) async {
  // Automatically selects CDC-ACM, FTDI, CP210x, or CH340/CH341 by (vid, pid) / descriptors
  final ch = await ALLBlueSerial.open(SerialEndpoint(
    path: 'android-usb:$vid:$pid',
    baudRate: 921600,
    androidFd: authorizedUsbFd,
    vid: vid,
    pid: pid,
  ));
  await ch.close();
}
```

---

## Public API Reference

### `ALLBlueSerial` & Line-Coding Enums

| Symbol | Signature / Variants | Description |
| :--- | :--- | :--- |
| `ALLBlueSerial.open` | `Future<ALLBlueChannel> open(SerialEndpoint endpoint)` | Opens an exclusive 8-bit clean UART / USB-Serial byte channel. |
| `ALLBlueSerial.devices` | `Future<List<ALLBlueDevice>> devices({DeviceFilter? filter})` | Snapshot of attached serial ports (`SerialDetail`: `path`, `vid`, `pid`, `serialNumber`). |
| `ALLBlueSerial.discover` | `Stream<ALLBlueDevice> discover({DeviceFilter? filter, int queueCapacity = 256})` | Streams live USB-Serial / TTY hotplug arrivals until canceled. |
| `SerialParity` | `none (0)`, `odd (1)`, `even (2)` | Parity bit generation and checking mode. |
| `SerialStopBits` | `one (1)`, `two (2)` | Stop bits per UART character frame. |
| `SerialFlowControl` | `none (0)`, `rtsCts (1)`, `xonXoff (2)` | Hardware `RTS/CTS` or software `XON/XOFF` flow control. |

### `SerialEndpoint` Parameters

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `path` | `String` | *(required)* | OS port identifier (`COM3`, `/dev/ttyUSB0`, `/dev/cu.usbmodem*`, or `webserial:...`). |
| `baudRate` | `int` | `115200` | Baud rate in bits/s (supports standard and custom rates like `250000`, `921600`, `1500000`). |
| `dataBits` | `int` | `8` | Character size (`5`, `6`, `7`, or `8` bits). |
| `parity` | `SerialParity` | `SerialParity.none` | `none`, `odd`, or `even`. |
| `stopBits` | `SerialStopBits` | `SerialStopBits.one` | `one` or `two` stop bits. |
| `flowControl` | `SerialFlowControl` | `SerialFlowControl.none` | `none`, `rtsCts`, or `xonXoff`. |
| `androidFd` | `int?` | `null` | Authorized Android `UsbDeviceConnection` FD (`null` on desktop/Web). |
| `vid` | `int?` | `null` | USB bridge Vendor ID (used for Android USB-UART chip matching & Web Serial fallback). |
| `pid` | `int?` | `null` | USB bridge Product ID (used for Android USB-UART chip matching & Web Serial fallback). |
| `ringCapacity` | `int` | `0` | Track B ring-buffer capacity (`0` uses core default capacity). |

---

## Standalone Flutter Web (`navigator.serial` + WASM)

When using `allblue_serial` **standalone** on Flutter Web (without the [`allblue`](https://pub.dev/packages/allblue) umbrella), instantiate `allblue_wasm.wasm` via `loadSerialWasmAbi` and register `SerialWebDriver`:

```dart
import 'dart:typed_data';
import 'package:allblue_core/allblue_core.dart' show ALLBlue;
import 'package:allblue_serial/allblue_serial.dart';

Future<void> initStandaloneSerialWeb(Uint8List wasmBytes) async {
  final wasm = await loadSerialWasmAbi(wasmBytes);
  ALLBlue.registerRuntime(createBrowserSerialWebDriver(wasm));
}
```

- **Web Serial Permission Prerequisite**: Browsers require `navigator.serial.requestPort()` inside a user gesture (`https://` or `http://localhost`, Chromium-based desktop browsers) before a port appears in `navigator.serial.getPorts()`. Granted ports surface in `ALLBlueSerial.devices()` with synthetic IDs (`webserial:<vidHex>:<pidHex>:<index>`) and can also be matched by `(vid, pid)` in `SerialEndpoint`.

---

## Platform Setup & Permissions

| Platform | Configuration Details |
| :--- | :--- |
| **Linux** | Add your user to `dialout` (Debian/Ubuntu) or `uucp` (Arch/Fedora) so `/dev/ttyUSB*` and `/dev/ttyACM*` open without root: `sudo usermod -aG dialout $USER` (re-login after). Ports are locked exclusively with `ioctl(TIOCEXCL)`. |
| **macOS** | Always use callout device paths `/dev/cu.*` (emitted automatically by `ALLBlueSerial.devices()`) rather than `/dev/tty.*`, which block on hardware carrier-detect (`DCD`). For sandboxed macOS apps, enable `<key>com.apple.security.device.serial</key><true/>` in `.entitlements`. |
| **Windows** | Port names `COM1`..`COM256` are normalized to `\\.\COMx` automatically and opened exclusively (`dwShareMode = 0`) with dual-event `FILE_FLAG_OVERLAPPED`. |
| **Android** | Bundled `AndroidManifest.xml` declares `android.hardware.usb.host` (`required="false"`). Attach context via `io.allblue.flutter.serial.ALLBlueSerialPlugin.attachContext(context)` and request USB OTG permission with `ALLBlueSerialPlugin.requestPermission(usbDevice, timeoutMs)`. |
| **iOS** | Not supported — iOS does not expose POSIX `/dev/cu.*` or USB Host UART bridges to third-party apps (use [`allblue_ble`](https://pub.dev/packages/allblue_ble) or [`allblue_classic`](https://pub.dev/packages/allblue_classic) MFi). |
| **Native Assets** | Resolved via `allblue_core/hook/build.dart` (`ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, `ALLBLUE_CACHE_DIR`, `ALLBLUE_MIRROR_URL`, `ALLBLUE_OFFLINE=1`). |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
