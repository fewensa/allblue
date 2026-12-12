![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue & ALLBlueHid (Swift 6)

The [release mirror](https://github.com/fewensa/allblue-release) publishes SwiftPM packages at its root and Maven artifacts under [`maven/`](https://github.com/fewensa/allblue-release/tree/main/maven). Development and issue tracking live in [fewensa/allblue](https://github.com/fewensa/allblue).

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Swift 6.0](https://img.shields.io/badge/Swift-6.0%20Strict%20Concurrency-f05138.svg)](https://github.com/fewensa/allblue-release)
[![Platforms](https://img.shields.io/badge/Platforms-iOS%2013%2B%20%7C%20macOS%2010.15%2B%20%7C%20Linux-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Apple & Linux SwiftPM)**: Swift 6 `Sendable` `async/await` & `AsyncThrowingStream` SDK with SHA-256 pinned 5-slice Apple `XCFramework` bundles and `PrivacyInfo.xcprivacy`.

**ALLBlue for Swift** (`https://github.com/fewensa/allblue-release.git`) delivers strict-concurrency-clean (`-strict-concurrency=complete`) Swift 6 bindings over **ALLBlue**'s compact zero-Tokio native library. It ships two independent SwiftPM library products in one package — `ALLBlue` for unified byte streams and `ALLBlueHid` for discrete HID report devices — backed by prebuilt 5-slice Apple `XCFramework`s on iOS 13+ and macOS 10.15+, plus native shared/static linking on Linux.

---

## Platform & Capability Support

| Capability | iOS | macOS | Linux |
| :--- | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | — | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | ✅ | ✅ | — |
| **USB** *(Bulk / Vendor / Printer)* | — | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | — | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | — | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | — | ✅ | ✅ |

HID report I/O uses the standalone companion.

---

## Bounded open

```swift
let retry = OpenRetry(maxAttempts: 2, delay: 0.3, timeout: 8)
let channel = try await ALLBlue.open(endpoint, retry: retry)
defer { channel.close() }
```

Durations are seconds. The timeout covers preparation and retry waits. Pass `interactive: true` to allow a user-driven access request.

## Discovery activity

```swift
for try await active in ALLBlue.watchDiscoveryState(transport: .net) {
    showDiscovering(active)
}
```

The first value is the current state. Cancel the observing task to end a pending read. Use `try ALLBlue.isDiscovering()` for an aggregate snapshot.

## `ALLBlueHid` Products

| Marine Codename | Hardware Bus | SwiftPM Product | Native OS Drivers |
| :--- | :--- | :---: | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | `ALLBlue` | Apple `CoreBluetooth` · Linux BlueZ D-Bus |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `ALLBlue` | iOS/macOS `ExternalAccessory` (MFi) · macOS `IOBluetooth` · Linux BlueZ RFCOMM |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `ALLBlue` | macOS `IOKit` + `libusb` · Linux `usbfs` + `libusb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `ALLBlue` | macOS & Linux POSIX `termios` |
| **Dolphin** | **Net** | `ALLBlue` | Raw TCP/UDP and parameterized UDP/mDNS discovery |
| **Anglerfish** *(Sibling)* | **HID** *(Discrete Reports)* | `ALLBlueHid` | macOS `IOHIDManager` · Linux `hidraw` / `uhid` |

---

## Installation (Swift Package Manager)

Add `allblue-release` to your `Package.swift` or Xcode **Package Dependencies** and attach `ALLBlue`, `ALLBlueHid`, or both to your target:

```swift
dependencies: [
    .package(url: "https://github.com/fewensa/allblue-release.git", from: "0.4.1"),
],
targets: [
    .target(
        name: "MyHardwareApp",
        dependencies: [
            .product(name: "ALLBlue", package: "allblue-release"),
            .product(name: "ALLBlueHid", package: "allblue-release"), // optional standalone HID product
        ]
    ),
]
```

### Apple Platform `Info.plist` Requirements

Both `ALLBlue` and `ALLBlueHid` embed App Store `PrivacyInfo.xcprivacy` manifests automatically. Declare the standard Apple hardware usage keys in your app's `Info.plist` for the transports you open:

- **BLE (`CoreBluetooth`) / macOS Classic**: `NSBluetoothAlwaysUsageDescription`
- **iOS / macOS MFi (`ExternalAccessory`)**: `UISupportedExternalAccessoryProtocols` (listing each protocol string such as `"com.vendor.datapath"`)

---

## Architecture & Broadcast-Tee Concurrency

Inbound frames are fanned out in native code before reaching Swift's structured concurrency runtime. `ch.watch()` (`AsyncThrowingStream<Data, Error>`) and `ch.read()` / `ch.readExact()` never steal bytes from one another, and cancelling a `Task` or breaking out of `for try await` immediately triggers `onTermination` to stop native scans or watcher callbacks:

```mermaid
flowchart LR
    HW["ALLBlueEndpoint<br/>.ble · .classic · .usb · .serial · .tcp · .udp"]
    TEE(("Native<br/>Broadcast-Tee"))
    TA["Track A · Async Streams<br/>ch.watch() -> AsyncThrowingStream&lt;Data, Error&gt;<br/>ch.watchState() -> AsyncStream&lt;ConnectionState&gt;"]
    TB["Track B · Pull Ring Buffer<br/>await ch.read() · await ch.readExact() · ch.tryRead()<br/>ch.clearReadBuffer() leaves Track A intact"]
    TX["Outbound WriteMode<br/>.default (0) · .singlePacket (1) · .chunked (2)<br/>.ivtFf03 (3) · .customFlow (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> PACKETS["Packet boundaries · watchPackets"]
    TEE --> TA
    TEE --> TB
    TX -- "await ch.write(data, mode:)" --> HW
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. It reports the concrete transports available in the linked library on this OS.

```swift
let available = ALLBlue.supportedTransports
let showUSB = ALLBlue.supportsTransport(.usb)
```

## Quick Start

### Discovery, `ALLBlue.open`, and Dual-Track `watch()`

```swift
import ALLBlue
import Foundation

func printOverBle(payload: Data) async throws {
    // 1. Live BLE discovery — breaking out of the loop cancels the OS CoreBluetooth/BlueZ scan
    var discoveredEndpoint: ALLBlueEndpoint?
    for try await device in ALLBlue.discover(
        transport: .ble,
        filter: { $0.name?.hasPrefix("PRT-") == true }
    ) {
        discoveredEndpoint = device.toEndpoint()
        break
    }

    // 2. Open with built-in IVT FF03 credit & dynamic MTU flow control
    let ch = try await ALLBlue.open(
        discoveredEndpoint ?? .ble(
            deviceId: "AA:BB:CC:DD:EE:FF",
            profile: .ivtFf00,
            writeMode: .ivtFf03
        )
    )
    defer { ch.close() }

    // 3. Observe inbound packets on Track A without stealing from Track B `readExact`
    let tap = Task {
        for try await chunk in ch.watch() {
            print("Wiretap observed \(chunk.count) bytes")
            break
        }
    }
    defer { tap.cancel() }

    try ch.clearReadBuffer()
    try await ch.write(payload, mode: .ivtFf03)
    let ack = try await ch.readExact(length: 4, timeout: 3.0)
    print("Printer ACK: \(ack as NSData)")
}
```

### BLE adapter, profile and GATT reads

```swift
let state = try await ALLBlueBle.adapterState()
for try await state in ALLBlueBle.watchAdapterState() {
    showAdapter(state)
    break
}

let channel = try await ALLBlue.open(.ble(deviceId: deviceId, preferredMtu: 247))
defer { channel.close() }
if let ble = channel as? ALLBlueBleChannel {
    let selected = try await ble.profileInfo()
    let limits = try await ble.mtu()
    let status = try await ble.readCharacteristic("ff04", serviceUuid: "ff00")
    print(selected.writeUuid, limits.effectivePayload, status)
}
```

Discovery exposes the advertised local name, observed address, signed TX power, ordered manufacturer records and service data on `BleDetail`. Observe payload limit changes with `ble.watchMtu()`. BLE endpoints accept ordered `profileCandidates`, `interChunkDelay` and `writeStallTimeout` in seconds, and opt-in `ivtFallbackOnCreditTimeout`.

### Custom BLE Flow Control, Apple MFi, macOS USB, and Serial

```swift
import ALLBlue
import Foundation

func configureEndpoints(payload: Data) async throws {
    // Custom GATT UUIDs + @Sendable CustomFlowConfig parser
    let customFlow = CustomFlowConfig(initialCredits: 8, initialMtu: 200) { pkt in
        guard pkt.count >= 4, pkt[0] == 0xA5 else { return FlowDecision() }
        let mtu = Int32(pkt[2]) | (Int32(pkt[3]) << 8)
        return FlowDecision(creditDelta: Int32(pkt[1]), newMtu: mtu)
    }

    let ble = try await ALLBlue.open(
        .ble(
            deviceId: "AA:BB:CC:DD:EE:FF",
            profile: .custom,
            serviceUuid: "6E400001-B5A3-F393-E0A9-E50E24DCCA9E",
            writeUuid:   "6E400002-B5A3-F393-E0A9-E50E24DCCA9E",
            notifyUuid:  "6E400003-B5A3-F393-E0A9-E50E24DCCA9E",
            flowUuid:    "6E400004-B5A3-F393-E0A9-E50E24DCCA9E",
            writeWithResponse: false,
            writeMode: .customFlow,
            customFlow: customFlow
        )
    )
    defer { ble.close() }
    try await ble.write(payload, mode: .customFlow)

    // iOS / macOS Apple MFi ExternalAccessory
    let mfi = try await ALLBlue.open(
        .classic(deviceId: "00112233-4455-6677-8899-AABBCCDDEEFF", mfiProtocol: "com.vendor.datapath")
    )
    defer { mfi.close() }
    try await mfi.write(payload)

    #if os(macOS) || os(Linux)
    // USB & Serial UART on macOS / Linux
    let usb = try await ALLBlue.open(.usb(vid: 0x0FE6, pid: 0x811E, backend: .auto))
    defer { usb.close() }
    try await usb.write(payload)

    let uart = try await ALLBlue.open(
        .serial(path: "/dev/cu.usbserial-1410", baudRate: 115_200, flowControl: .rtsCts)
    )
    defer { uart.close() }
    try await uart.write(Data("AT+VER?\r\n".utf8))
    #endif
}
```

### Standalone Discrete HID Reports (`import ALLBlueHid`)

```swift
import ALLBlueHid
import Foundation

func readHidScanner() async throws {
    let devices = try await ALLBlueHidDevice.devices { info in
        info.vid == 0x05E0 && info.usagePage == 0xFF00
    }
    guard let first = devices.first else { return }

    let hid = try await ALLBlueHidDevice.open(first)
    defer { hid.close() }

    try hid.clearReadBuffer()
    try await hid.sendFeatureReport(reportId: 0x02, data: Data([0x01, 0x05, 0x00, 0x00]))
    let feature = try await hid.getFeatureReport(reportId: 0x02, maxBytes: 64)
    _ = feature

    try await hid.writeOutputReport(reportId: 0x01, data: Data([0xA0, 0x01, 0x00]))
    let report = try await hid.readInputReport(maxBytes: 64, timeout: 2.0)
    print("HID report 0x\(String(report.reportId, radix: 16)): \(report.data.count) bytes")
}
```

---

## API Reference Overview

### `ALLBlue` & `ALLBlueChannel`

- **Discovery & Open**:
  - `ALLBlue.open(_ endpoint: ALLBlueEndpoint) async throws -> ALLBlueChannel`
  - `ALLBlue.devices(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil) async throws -> [ALLBlueDevice]`
  - `ALLBlue.discover(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil) -> AsyncThrowingStream<ALLBlueDevice, Error>`
- **`ALLBlueChannel`**:
  - `state: ConnectionState` · `maxPacketSize: Int` · `disconnectReason: DisconnectReason?`
  - `write(_ data: Data, mode: WriteMode = .default) async throws`
  - `writeReport(_ data: Data, mode: WriteMode = .default, withResponse: Bool? = nil, characteristicUuid: String? = nil, onSubmitted: (@Sendable () -> Void)? = nil) async throws -> WriteReport`
  - `cancelWrites() throws` cuts off writes already admitted on this channel.
  - `read(maxBytes: Int = 4096, timeout: TimeInterval = 2) async throws -> Data`
  - `readExact(length: Int, timeout: TimeInterval = 2) async throws -> Data`
  - `tryRead(maxBytes: Int = 4096) throws -> Data` · `clearReadBuffer() throws`
  - `watch(queueCapacity: Int = 256) -> AsyncThrowingStream<Data, Error>`
  - `watchState() -> AsyncStream<ConnectionState>`
  - `setCustomFlow(_ config: CustomFlowConfig?) throws`
  - `close()` (idempotent; also invoked automatically in `deinit`)
- **Errors**: `ALLBlueError` (`LocalizedError`, `Sendable`) with `code: ALLBlueError.Code` (`.invalidArgument`, `.notFound`, `.permission`, `.timeout`, `.disconnected`, `.packetTooBig`, `.unsupported`, `.busy`, `.io`, `.internalError`) and `message: String`.

The first terminal cause is available when the state stream yields `.disconnected`.
The data and packet streams finish on disconnect. The packet stream retains the
latest 256 packets when the consumer falls behind.
`writeReport` preserves confirmed progress and an operational error together.
`submittedUnknownBytes` is nil if the backend cannot measure that count.
`onSubmitted` fires before return when the backend observes handoff of the full payload.

Open an existing caller-managed connection with
`try await ALLBlue.open(CustomEndpoint(driver: driver))`. The driver supplies
I/O and receives one attachment-specific sink for inbound events.
`framing: .datagram` preserves datagram boundaries. A driver implementing
`CustomGatt` returns the usual `ALLBlueBleChannel` with typed GATT methods.

Channel close detaches a borrowed driver and leaves its connection with its owner.
`ownership: .transferred` requires `TransferableCustomDriver` and accepts ownership
when attach starts. ALLBlue detaches a failed or late attachment and closes a
transferred driver after it settles. A custom attachment is attempted once.

### `ALLBlueHid` (`ALLBlueHidDevice`)

- `ALLBlueHidDevice.devices(filter:) async throws -> [ALLBlueHidInfo]`
- `ALLBlueHidDevice.discover(filter:) -> AsyncThrowingStream<ALLBlueHidInfo, Error>`
- `ALLBlueHidDevice.open(_ info: ALLBlueHidInfo) async throws -> ALLBlueHidDevice`
- `writeOutputReport(reportId: UInt8, data: Data) async throws` · `readInputReport(maxBytes: Int = 4096, timeout: TimeInterval = 2) async throws -> HidInputReport`
- `writeReport(reportId: UInt8, data: Data, onSubmitted: (@Sendable () -> Void)? = nil) async throws -> HidWriteReport` · `cancelWrites() throws`
- `sendFeatureReport(reportId: UInt8, data: Data) async throws` · `getFeatureReport(reportId: UInt8, maxBytes: Int = 4096) async throws -> Data`
- `watchInputReports(queueCapacity: Int = 256) -> AsyncThrowingStream<HidInputReport, Error>` · `clearReadBuffer() throws` · `close()`

---

## Local Source Builds, Linux Linking & Mirror Overrides

On Apple platforms, `allblue-release` downloads SHA-256 verified 5-slice `XCFramework` bundles (`ios-arm64`, `ios-arm64_x86_64-simulator`, `ios-arm64_x86_64-maccatalyst`, `macos-arm64_x86_64`) automatically. For Linux builds, local development checkouts, or enterprise mirrors, `Package.swift` honors:

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Switches SwiftPM from binary `XCFramework` targets to local `-L` / `-rpath` linking against `liballblue` & `liballblue_hid` (required on Linux). |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Links against `rust/target/release-ffi` (or `ALLBLUE_LIB_DIR`) inside an ALLBlue source checkout. |
| `ALLBLUE_MIRROR_URL` | Rewrites binary `XCFramework` download URLs while preserving SwiftPM SHA-256 checksum verification. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

For TCP, `channel.netInfo` retains the socket’s observed local and remote IP,
port, and IPv6 scope after close. Missing fields are nil. Other channels have
a nil snapshot.

### Bounded HID open

Use `ALLBlueHidDevice.open(info, retry: HidOpenRetry(maxAttempts: 2, delay: 0.1, timeout: 2))`
for a bounded open. The timeout covers device lookup, attempts, and delays.
Task cancellation wakes a pending controlled open. Omit `retry` for one attempt.

### HID discovery activity

The standalone HID stream yields the current state first. Cancellation wakes a task waiting for the next change.

```swift
let active = try ALLBlueHidDevice.isDiscovering()
for try await state in ALLBlueHidDevice.watchDiscoveryState() {
    updateIndicator(state)
}
```

### Classic accessory preparation

On iOS, call the picker from a task while the UI loop is running. Register the observer before querying the initial device list. The picker, the refreshed snapshot, and the app's selection are separate steps. macOS supports the observer and returns `.unsupported` for the picker. Linux returns `.unsupported` for both.

```swift
let watcher = try ALLBlueClassic.watchAccessories()
let updates = Task {
    for try await event in watcher { updateAccessoryList(event) }
}
defer {
    watcher.stop()
    updates.cancel()
}
try await ALLBlueClassic.showAccessoryPicker()
let devices = try await ALLBlue.devices(transport: .classic)
guard let selected = devices.first(where: { $0.id == selectedID }) else { return }
let channel = try await ALLBlue.open(.classic(deviceId: selected.id, mfiProtocol: declaredProtocol))
defer { channel.close() }
try await channel.write(payload)
```

Declare the protocol in `UISupportedExternalAccessoryProtocols` for the host app. Configure a direct RFCOMM endpoint with its own `rfcommChannel`.

### Check and request access

```swift
let request = AccessRequest.open(endpoint)
let passive = try await ALLBlue.accessStatus(request)
showStatus(passive.status)

// In the user's Authorize action.
let prepared = try await ALLBlue.requestAccess(request)
if prepared.status == .ready, let target = prepared.endpoint {
    let channel = try await ALLBlue.open(target, interactive: false)
    defer { channel.close() }
    try await channel.write(payload)
}
```

Use `.discover(transport)` for scan access and `.select(template)` for first-time selection. If the result is `.requiresOperation`, call `open(_:interactive:)` or `discover(transport:interactive:)` with interaction enabled on the user's next action.

### Scoped Classic pairing

`AccessRequest.pair(endpoint)` uses the host-default flow. An optional async
handler is supported by IOBluetooth on macOS and BlueZ on Linux. iOS MFi uses
the [ExternalAccessory picker](#classic-accessory-preparation) and returns
`.unsupported` for app-supplied pairing handlers.

```swift
let endpoint = ALLBlueEndpoint.classic(deviceId: selectedId)
let request = AccessRequest.pair(endpoint, handler: { prompt in
    switch prompt.kind {
    case .requestPin:
        guard let pin = await ui.requestPin(for: prompt.deviceId) else { return .cancel }
        return .pin(pin)
    case .confirm:
        return await ui.confirm(prompt.passkey, for: prompt.deviceId) ? .accept : .reject
    case .displayPin:
        await ui.showPin(prompt.displayPin, for: prompt.deviceId)
        return .accept
    }
})
let status = try await ALLBlue.accessStatus(request)
await ui.showPairingStatus(status.status)

// In the user's Pair action.
let paired = try await ALLBlue.requestAccess(request, timeout: 30)
if paired.status == .ready, let target = paired.endpoint {
    let channel = try await ALLBlue.open(target, interactive: false)
    defer { channel.close() }
    try await channel.write(payload)
}
```

Use actor isolation for UI work. A handler task is cancelled when a prompt
ends. Replies after the operation's deadline are discarded.

## Selecting a native product

Use `ALLBlue` for full iOS and macOS support or `ALLBlueIOS` for a smaller
iOS-only download. For wireless, Bluetooth, or net binaries, select
`ALLBlueWireless`, `ALLBlueBluetooth`, or `ALLBlueNet`, with an optional
`IOS` suffix. Select one product per application and keep `import ALLBlue`.
[Native distribution profiles](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md)
