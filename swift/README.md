# ALLBlue for Swift

The package provides two Swift 6 libraries for iOS 14+, macOS 12+, and Linux. Import `ALLBlue` for BLE, Classic, USB, and serial channels. Import `ALLBlueHid` independently for discrete HID reports. Both products include their privacy manifest.

## Local build

From the repository root, build the native libraries and run the Swift tests:

```sh
export CARGO_BUILD_JOBS=4
cargo build --manifest-path rust/Cargo.toml --release -p allblue-ffi -p allblue-hid-ffi
ALLBLUE_BUILD_FROM_SOURCE=1 swift test --package-path swift
```

Set `ALLBLUE_LIB_DIR` to an absolute library directory to use a different build. Either variable selects the local C targets, which import the repository's public headers. The linker accepts both packaged names (`liballblue` and `liballblue_hid`) and Cargo output names (with the `_ffi` suffix). Keep this directory available to the dynamic loader when using shared libraries.

## Apple binaries

With both local-build variables unset, SwiftPM links XCFrameworks. Release manifests supply the archive URLs and SHA-256 checksums. Set `ALLBLUE_MIRROR_URL` to a mirror's download root to fetch the same pinned archives from its version directory. For a development checkout before release pins exist, run `scripts/build-xcframework.sh` on macOS to populate `dist/`.

Add the checkout's `swift` directory as a local package dependency and select the product your application uses.

## Channels

```swift
import ALLBlue
import Foundation

func exchange(path: String) async throws -> Data {
    let channel = try await ALLBlue.open(.serial(path: path))
    defer { channel.close() }

    async let reply = channel.readExact(length: 2, timeout: 1)
    try await channel.write(Data([0x41, 0x0D]))
    return try await reply
}
```

Use `ALLBlue.devices(transport:filter:)` for a snapshot or iterate `ALLBlue.discover(transport:filter:)` for live discovery. A device's `toEndpoint()` preserves the identifiers needed to open it. Timeouts use seconds. Each `watch(queueCapacity:)` receives an independent copy of incoming packets. Its bounded buffer drops the oldest packet on overflow. Direct reads and `clearReadBuffer()` operate on a separate byte queue. Cancel the consuming task to detach a watcher or stop a scan.

For user-defined flow control, install a `CustomFlowConfig` and write with `.customFlow`. The synchronous parser receives one flow packet and returns the credit delta and new MTU (zero keeps the current MTU). Pass `nil` to clear the parser.

## HID reports

```swift
import ALLBlueHid
import Foundation

func exchangeReport(with info: ALLBlueHidInfo) async throws -> HidInputReport {
    let device = try await ALLBlueHidDevice.open(info)
    defer { device.close() }
    try await device.writeOutputReport(reportId: 2, data: Data([0, 7]))
    return try await device.readInputReport(maxBytes: 64)
}
```

Obtain devices with `ALLBlueHidDevice.devices(filter:)` or `discover(filter:)`. Supply the report ID separately from its payload, including ID zero for unnumbered reports. Feature reports use the same convention. A short input buffer leaves the complete report queued for a larger read.
