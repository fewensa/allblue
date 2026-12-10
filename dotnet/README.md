![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue (.NET)

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![.NET 8.0+](https://img.shields.io/badge/.NET-8.0%2B%20%7C%20NativeAOT-512bd4.svg)](https://www.nuget.org/packages/ALLBlue)
[![Version](https://img.shields.io/badge/version-0.2.11-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (.NET 8+ NativeAOT)**: BLE, Bluetooth Classic, USB, and Serial unified behind `System.IO.Stream`, `IAsyncDisposable`, and `IAsyncEnumerable<T>`.

`ALLBlue` is the NativeAOT-compatible C# / `.NET 8+` SDK (`IsAotCompatible = true`) for **ALLBlue**. It uses source-generated `LibraryImport` P/Invoke and `[UnmanagedCallersOnly]` trampolines over a compact zero-Tokio native library with 7 bundled RIDs, zero-allocation `ReadOnlySpan<byte>` custom flow-control callbacks, and full `System.IO.Stream` compatibility (`StreamReader`, `StreamWriter`, `CopyToAsync`, and `System.IO.Pipelines`).

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

---

## Bounded open

```csharp
var retry = new OpenRetry(2, TimeSpan.FromMilliseconds(300), TimeSpan.FromSeconds(8));
await using var channel = await AllBlue.ALLBlue.OpenAsync(endpoint, ct: cancellationToken, retry: retry);
```

The timeout covers preparation and retry waits. Pass `interactive: true` to allow a user-driven access request.

## Discovery activity

```csharp
await foreach (bool active in AllBlue.ALLBlue.WatchDiscoveryStateAsync(Transport.Net, cancellationToken))
    ShowDiscovering(active);
```

The first value is the current state. Cancelling the token ends a pending read. Use `ALLBlue.IsDiscovering()` for an aggregate snapshot.

## Marine Codenames

`ALLBlue` connects five transports behind typed `Endpoint` records in `AllBlue.Endpoints` and one `ALLBlueChannel`:

| Marine Codename | Hardware Bus | Endpoint Record | Physical & Protocol Highlights |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | `BleEndpoint` | Dynamic MTU chunking, `WriteMode.IvtFf03` credit flow control, and zero-alloc `CustomFlowConfig` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `ClassicEndpoint` | Sustained RFCOMM / SPP byte streams and Apple MFi `ExternalAccessory` protocols |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `UsbEndpoint` | Driverless Windows `UsbPrint` / `WinUsb` probing, macOS `IOKit`, Linux `usbfs`, and `Libusb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `SerialEndpoint` | 8-bit clean POSIX `termios` and Win32 overlapped COM ports with `RtsCts` / `XonXoff` flow control |
| **Dolphin** | **Net** | `TcpEndpoint` / `UdpEndpoint` | Raw TCP/UDP and parameterized UDP/mDNS discovery |
| **Anglerfish** *(Sibling)* | **HID** *(Discrete Reports)* | [`ALLBlue.Hid`](https://www.nuget.org/packages/ALLBlue.Hid) | Standalone sibling NuGet package (`ALLBlueHidDevice`) for framed `Output`, `Input`, and `Feature` reports |

---

## Installation

```sh
dotnet add package ALLBlue --version 0.2.11
```

For discrete USB/Bluetooth HID report devices (`[ReportId + Data]`), install the standalone [`ALLBlue.Hid`](https://www.nuget.org/packages/ALLBlue.Hid) NuGet package.

### Bundled Native Runtime Identifiers (7 RIDs)

The NuGet package ships stripped, zero-Tokio native `allblue` binaries under `runtimes/<rid>/native/` and works with `dotnet publish -p:PublishAot=true`:

| OS | Bundled NuGet RIDs | Native OS Drivers |
| :--- | :--- | :--- |
| **Windows** | `win-x64`, `win-arm64`, `win-x86` | WinRT BLE, Winsock RFCOMM, `usbprint.sys` + WinUSB + `libusb`, Win32 Overlapped COM |
| **Linux** (`glibc >= 2.17`) | `linux-x64`, `linux-arm64`, `linux-arm` | BlueZ D-Bus (BLE), BlueZ RFCOMM, `usbfs` + `libusb`, POSIX `termios` |
| **macOS** (`11.0+`) | `osx` (`arm64` + `x86_64` universal2) | CoreBluetooth, IOBluetooth / MFi EA, IOKit + `libusb`, POSIX `termios` |

---

## Architecture & Broadcast-Tee `Stream` Model

`ALLBlueChannel` subclasses `System.IO.Stream` and implements `IAsyncDisposable`. Inbound packets are split in native code so push streams (`WatchAsync`) and pull reads (`Read` / `ReadExactAsync`) never steal bytes from each other:

```text
Hardware Endpoint (BLE | Classic | USB | Serial | Net)
  |
  +-- Inbound RX --> [ Native Broadcast-Tee ]
  |                        |
  |                        +--> Track A: ch.WatchAsync(ct) -> IAsyncEnumerable<ReadOnlyMemory<byte>>
  |                        |             ch.WatchPacketsAsync(ct) preserves packet boundaries
  |                        |             ch.WatchStateAsync(ct) -> IAsyncEnumerable<ConnectionState>
  |                        |
  |                        +--> Track B: ch.Read / ReadAsync / ReadExact / ReadExactAsync / TryRead
  |                                      ch.ClearReadBuffer() clears Track B without affecting Track A
  |
  +-- Outbound TX <- [ WriteMode Engine ]
                       Default (0) | SinglePacket (1) | Chunked (2) | IvtFf03 (3) | CustomFlow (1000)
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. If an older native library lacks the query, the SDK returns an empty set.

```csharp
IReadOnlySet<Transport> available = ALLBlue.SupportedTransports;
bool showUsb = ALLBlue.SupportsTransport(Transport.Usb);
```

## Quick Start

### Async Discovery, `OpenAsync`, and Dual-Track `WatchAsync`

```csharp
using AllBlue;
using AllBlue.Endpoints;

using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
CancellationToken ct = cts.Token;

// 1. Snapshot attached USB devices matching a Vendor ID
IReadOnlyList<ALLBlueDevice> usbPrinters = await ALLBlue.DevicesAsync(
    Transport.Usb,
    filter: d => d.Detail is DeviceDetail.UsbDetail { Vid: 0x0FE6 },
    ct);

// 2. Or stream live BLE advertisements; breaking out stops the native OS scan immediately
await foreach (ALLBlueDevice dev in ALLBlue.DiscoverAsync(
    Transport.Ble,
    filter: d => d.Detail is DeviceDetail.BleDetail { Rssi: > -75 } && (d.Name?.StartsWith("PRT-") ?? false),
    ct))
{
    await using ALLBlueChannel ch = await ALLBlue.OpenAsync(dev.ToEndpoint(), ct);
    ch.ClearReadBuffer();
    await ch.WriteAsync(new byte[] { 0x10, 0x04, 0x01 }, WriteMode.Default, ct);
    byte[] ack = await ch.ReadExactAsync(length: 4, TimeSpan.FromSeconds(2), ct);
    break;
}
```

### Standard `System.IO.Stream` Interop & Zero-Allocation `CustomFlowConfig`

```csharp
using System.IO;
using System.Text;
using AllBlue;
using AllBlue.Endpoints;

// Serial UART with StreamWriter / StreamReader over ALLBlueChannel
await using (ALLBlueChannel uart = await ALLBlue.OpenAsync(
    new SerialEndpoint("/dev/ttyUSB0", BaudRate: 115_200, FlowControl: SerialFlowControl.RtsCts), ct))
{
    using var writer = new StreamWriter(uart, Encoding.ASCII, leaveOpen: true) { NewLine = "\r\n" };
    using var reader = new StreamReader(uart, Encoding.ASCII, leaveOpen: true);
    await writer.WriteLineAsync("AT+VER?");
    await writer.FlushAsync(ct);
    string? version = await reader.ReadLineAsync(ct);
}

// BLE with custom GATT UUIDs and zero-allocation ReadOnlySpan<byte> flow-control parser
var flow = new CustomFlowConfig(
    InitialCredits: 8,
    InitialMtu: 200,
    ParsePacket: static packet => packet.Length >= 4 && packet[0] == 0xA5
        ? new FlowDecision(CreditDelta: packet[1], NewMtu: packet[2] | (packet[3] << 8))
        : default);

await using (ALLBlueChannel ble = await ALLBlue.OpenAsync(
    new BleEndpoint(
        DeviceId: "DC:0D:30:11:22:33",
        Profile: BleProfile.Custom,
        ServiceUuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
        WriteUuid:   "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
        NotifyUuid:  "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
        FlowUuid:    "6e400004-b5a3-f393-e0a9-e50e24dcca9e",
        WriteMode: WriteMode.CustomFlow,
        CustomFlow: flow), ct))
{
    await ble.WriteAsync(firmwareBytes, WriteMode.CustomFlow, ct);
}
```

---

## API Reference Overview

### Static Entrypoint (`AllBlue.ALLBlue`)

| Method | Signature | Description |
| :--- | :--- | :--- |
| `Open` / `OpenAsync` | `Open(Endpoint) -> ALLBlueChannel`<br/>`OpenAsync(Endpoint, CancellationToken = default) -> ValueTask<ALLBlueChannel>` | Opens a bidirectional channel from `BleEndpoint`, `ClassicEndpoint`, `UsbEndpoint`, or `SerialEndpoint`. |
| `Devices` / `DevicesAsync` | `Devices(Transport = Transport.All, Func<ALLBlueDevice, bool>? = null) -> IReadOnlyList<ALLBlueDevice>`<br/>`DevicesAsync(..., CancellationToken = default)` | Immediate hardware snapshot. Call `ALLBlueDevice.ToEndpoint()` to convert any entry into an `Endpoint`. |
| `DiscoverAsync` | `DiscoverAsync(Transport = Transport.All, Func<ALLBlueDevice, bool>? = null, CancellationToken = default) -> IAsyncEnumerable<ALLBlueDevice>` | Live BLE / Classic / USB / Serial discovery stream; stops native scanning on `break` or cancellation. |

### `ALLBlueChannel` (`Stream`, `IAsyncDisposable`)

| Member | Synchronous Overloads | Async Overloads (`ValueTask` / `IAsyncEnumerable`) |
| :--- | :--- | :--- |
| `State` | `ConnectionState State { get; }` | — |
| `MaxPacketSize` | `int MaxPacketSize { get; }` | — |
| `Write` | `Write(ReadOnlySpan<byte>, WriteMode)`<br/>`Write(byte[], WriteMode = Default)`<br/>`Write(ReadOnlyMemory<byte>, WriteMode = Default)` | `WriteAsync(ReadOnlyMemory<byte>, WriteMode, CancellationToken)`<br/>`WriteAsync(byte[], WriteMode = Default, CancellationToken)` |
| `Read` | `Read(Span<byte>, TimeSpan) -> int`<br/>`Read(int maxBytes, TimeSpan) -> byte[]`<br/>`Stream.Read(Span<byte>) -> int` (EOF = `0`) | `ReadAsync(Memory<byte>, TimeSpan, CancellationToken) -> ValueTask<int>`<br/>`ReadAsync(int maxBytes, TimeSpan, CancellationToken) -> ValueTask<byte[]>` |
| `ReadExact` | `ReadExact(Span<byte>, TimeSpan)`<br/>`ReadExact(int length, TimeSpan) -> byte[]` | `ReadExactAsync(Memory<byte>, TimeSpan, CancellationToken)`<br/>`ReadExactAsync(int length, TimeSpan, CancellationToken) -> ValueTask<byte[]>` |
| `TryRead` | `TryRead(Span<byte>) -> int`<br/>`TryRead(int maxBytes = 4096) -> byte[]` | — |
| `ClearReadBuffer` | `ClearReadBuffer()` | — |
| `Watch` | — | `WatchAsync(CancellationToken = default) -> IAsyncEnumerable<ReadOnlyMemory<byte>>` |
| `WatchState` | — | `WatchStateAsync(CancellationToken = default) -> IAsyncEnumerable<ConnectionState>` |
| `SetCustomFlow` | `SetCustomFlow(CustomFlowConfig? flow)` | — |
| `Close` / `Dispose` | `Close()` / `Dispose()` | `DisposeAsync() -> ValueTask` |

### Endpoint Records (`AllBlue.Endpoints`)

All endpoint records inherit `RingCapacity` (`nuint`) from `Endpoint`:

- `BleEndpoint(string DeviceId, BleProfile Profile = BleProfile.Auto, string? ServiceUuid = null, string? WriteUuid = null, string? NotifyUuid = null, string? FlowUuid = null, bool? WriteWithResponse = null, WriteMode WriteMode = WriteMode.Default, nuint OverrideChunkSize = 0, CustomFlowConfig? CustomFlow = null, TimeSpan ConnectTimeout = default)`
- `ClassicEndpoint(string DeviceId, string? SppUuid = null, string? MfiProtocol = null, bool Secure = true, TimeSpan ConnectTimeout = default)`
- `UsbEndpoint(ushort Vid, ushort Pid, string? SerialNumber = null, int InterfaceNumber = -1, int InEndpoint = -1, int OutEndpoint = -1, UsbBackend Backend = UsbBackend.Auto, int AndroidFd = -1, TimeSpan OpenTimeout = default)`
- `SerialEndpoint(string Path, uint BaudRate = 115200, byte DataBits = 8, SerialParity Parity = SerialParity.None, SerialStopBits StopBits = SerialStopBits.One, SerialFlowControl FlowControl = SerialFlowControl.None, int AndroidFd = -1, ushort Vid = 0, ushort Pid = 0)`

### Exceptions (`AllBlue.Exceptions`)

- `ALLBlueTimeoutException : TimeoutException` — thrown when `Read`, `ReadExact`, or `Open` exceeds its deadline (`ErrorCode.Timeout = -4`).
- `ALLBlueException : IOException` — exposes `ErrorCode Code` (`InvalidArgument = -1`, `NotFound = -2`, `Permission = -3`, `Disconnected = -5`, `PacketTooBig = -6`, `Unsupported = -7`, `Busy = -8`, `Io = -9`, `Internal = -10`).

---

## Native Library Resolution & Environment Overrides

`NativeLibrary.SetDllImportResolver` resolves `allblue` automatically from NuGet `runtimes/` assets or the verified cache, and honors these environment overrides:

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Loads `allblue.dll` or `liballblue.so`/`.dylib` (or `*_ffi`) directly from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-ffi` via Cargo (`--profile release-ffi`, using `ALLBLUE_SOURCE_DIR` or parent checkout). |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified archive cache path. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download` when fetching unbundled RIDs. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; requires bundled RID binaries, `ALLBLUE_LIB_DIR`, source build, or warm cache. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

Use `WriteReportAsync` to admit the write before moving work to the thread pool.
A Cancel button can call `channel.CancelWrites()` while this task is pending.
The same cutoff covers queued stream writes.

```csharp
var pending = channel.WriteReportAsync(payload, onSubmitted: ShowSubmitted);
var result = await pending;
ShowWriteResult(result);
```

Open a caller-managed connection by supplying an `ICustomDriver`.
`Attach` receives a fresh sink for this attachment. A stream driver pushes
ordered chunks. A datagram driver sets `Framing` to `DriverFraming.Datagram`
and pushes one complete packet per call. Feed `PushFlowControl` for credit
frames and `Disconnect` for a witnessed terminal event.

```csharp
await using var channel = await ALLBlue.OpenAsync(new CustomEndpoint(driver), ct);
var result = channel.WriteReport(command, onSubmitted: ShowSubmitted);
```

Borrowed ownership detaches and leaves the external connection open. Pass
`DriverOwnership.Transferred` to close it once. Ownership starts immediately
before `Attach`, and partial attachment runs the same cleanup. The driver
should stop its callbacks in `Detach`. Saved sinks ignore late events.

Implement `ICustomGattDriver` when the external session can read GATT values,
supply its selected profile, and report MTU limits. The ordinary open result
then exposes `channel.Ble`. Set `ObservesMtu` only if the driver can observe
changes. [Vendor driver example](tests/ALLBlue.Tests/CustomEndpointTests.cs)

An application adapter can wait for its per-write last-packet `sendDone` before
returning that packet's result. Signal `CustomWriteContext.Submitted()` at
observed submission. Confirmation describes the level the transport can
establish. Device application completion requires a protocol response.

A reported write preserves progress on cancellation and operational failure. Call
`CancelWrites()` from another thread to cancel writes underway on the channel.
The callback runs inside the write when the backend observes full submission.
Exceptions from the callback are returned in `CallbackError`.

```csharp
var report = channel.WriteReport(payload, onSubmitted: () => Console.WriteLine("Submitted"));
Console.WriteLine($"{report.Outcome}: {report.ConfirmedBytes} bytes at {report.Confirmation}");
```

Pass a BLE target to select a characteristic and its write property for one
report. The cancellation cutoff applies to targeted writes as soon as the
async call returns its pending operation.

```csharp
var target = new BleWriteTarget("fff6", WithResponse: false);
var sent = await channel.WriteReportAsync(payload, target, onSubmitted: ShowSubmitted, ct: ct);
```

When a state watcher reports a disconnect, inspect the channel's first terminal
cause. It stays available after close.

```csharp
await using var channel = await ALLBlue.OpenAsync(endpoint, ct);
await foreach (var state in channel.WatchStateAsync(ct))
    if (state == ConnectionState.Disconnected && channel.DisconnectReason is { } reason)
        Console.WriteLine($"{reason.Kind} {reason.Message}");
```

Query passive readiness with `ALLBlueBle.AdapterStateAsync(ct)` or watch it
with `ALLBlueBle.WatchAdapterStateAsync(ct)`. Use the typed BLE capability on a
channel opened through the ordinary facade.

```csharp
var endpoint = new BleEndpoint(device.Id) {
    PreferredMtu = 247, WriteStallTimeout = TimeSpan.FromSeconds(3),
    InterChunkDelay = TimeSpan.FromMilliseconds(8),
    ProfileCandidates = [new(BleUuidMatch.Prefix("0000fff0-"), BleUuidMatch.Exact("fff1"))]
};
await using var channel = await ALLBlue.OpenAsync(endpoint, ct);
if (channel.Ble is { } ble) {
    var resolved = await ble.GetProfileInfoAsync(ct);
    var value = await ble.ReadCharacteristicAsync(statusUuid, resolved.ServiceUuid, ct: ct);
    var limits = await ble.GetMtuAsync(ct);
}
```

`WatchMtuAsync(ct)` yields the initial snapshot and observed changes. Unknown
limits are null. An ordinary write uses the selected profile. Pacing defaults
to zero and IVT fallback defaults to false. The private BlueZ test exercises
credit exhaustion and opt-in fallback. [Provider test](../tests/ble-dotnet-zig/README.md)

BLE discovery keeps the device ID for opening and the advertised local name
separate from the display name. Payloads remain available after discovery ends.

```csharp
foreach (var device in await ALLBlue.DevicesAsync(Transport.Ble, ct: ct))
    if (device.Detail is DeviceDetail.BleDetail ad)
        foreach (var frame in ad.ManufacturerData)
            Console.WriteLine($"{device.Id} {ad.LocalName} {ad.Address} {ad.TxPowerDbm} {frame.CompanyId:X4}");
```

Look up service payloads by UUID in `ad.ServiceData`. Manufacturer frames stay
in advertisement order, including repeated company IDs.

For TCP, `channel.NetInfo` retains the socket’s observed local and remote IP,
port, and IPv6 scope after disposal. Missing fields are null. Other channels
have a null snapshot.

### Classic accessory preparation

`ALLBlueClassic.WatchAccessoriesAsync(ct)` is an async sequence of attach and detach changes on macOS. Dispose the enumerator or cancel its token when observation ends. The shipped Apple RID is macOS. The picker requires an iOS ExternalAccessory native library and returns `ErrorCode.Unsupported` on the desktop RIDs. Hosts without ExternalAccessory also return that error for the watcher.

```csharp
using var stop = new CancellationTokenSource();
await using var watcher = ALLBlueClassic.WatchAccessoriesAsync(stop.Token).GetAsyncEnumerator();
var next = watcher.MoveNextAsync(); // Register before the picker and refreshed snapshot.
try
{
    await ALLBlueClassic.ShowAccessoryPickerAsync(ct: ct);
    var devices = await ALLBlue.DevicesAsync(Transport.Classic, ct: ct);
    var selected = devices.Single(device => device.Id == selectedId);
    await using var channel = await ALLBlue.OpenAsync(
        new ClassicEndpoint(selected.Id, MfiProtocol: declaredProtocol), ct);
    await channel.WriteAsync(payload, ct);
}
finally
{
    stop.Cancel();
    try { await next; } catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
}
```

Declare the MFi protocol in `UISupportedExternalAccessoryProtocols` on the host. A direct RFCOMM listener uses the endpoint's separate `RfcommChannel` option.

### Check and request access

```csharp
var request = AccessRequest.Open(endpoint);
using var passive = await ALLBlue.AccessStatusAsync(request, ct: ct);
ShowStatus(passive.Status);

// In the user's Authorize action.
using var prepared = await ALLBlue.RequestAccessAsync(request, ct: ct);
if (prepared is { Status: AccessStatus.Ready, Endpoint: { } target })
{
    await using var channel = await ALLBlue.OpenAsync(target, new OpenOptions(Interactive: false), ct);
    await channel.WriteAsync(payload, ct);
}
```

Use `AccessRequest.Discover(transport)` to authorize scanning separately or `AccessRequest.Select(template)` to let a capable host select a device. For `AccessStatus.RequiresOperation`, call the intended open or `DiscoverAsync(transport, interactive: true)` from the user's action.

### Scoped Classic pairing

Use the optional handler on `AccessRequest.Pair(endpoint, handler)` with
Windows WinRT, Linux BlueZ and macOS IOBluetooth. Android bonding and Apple
MFi use platform-owned interactions. The managed-handler request returns
`AccessStatus.Unsupported` on those paths.

```csharp
var endpoint = new ClassicEndpoint(selectedId);
var request = AccessRequest.Pair(endpoint, async (prompt, token) =>
{
    if (prompt.Kind == PairingKind.RequestPin)
    {
        var pin = await ui.RequestPinAsync(prompt.DeviceId, token);
        return pin is null ? PairingReply.Cancel : PairingReply.Pin(pin);
    }
    if (prompt.Kind == PairingKind.DisplayPin)
    {
        await ui.ShowPinAsync(prompt.DeviceId, prompt.DisplayPin, token);
        return PairingReply.Accept;
    }
    return await ui.ConfirmAsync(prompt.DeviceId, prompt.Passkey, token)
        ? PairingReply.Accept : PairingReply.Reject;
});
using var status = await ALLBlue.AccessStatusAsync(request, ct: ct);
ui.ShowPairingStatus(status.Status);

// In the user's Pair action.
using var paired = await ALLBlue.RequestAccessAsync(request, TimeSpan.FromSeconds(30), ct);
if (paired is { Status: AccessStatus.Ready, Endpoint: { } target })
{
    await using var channel = await ALLBlue.OpenAsync(target, new OpenOptions(Interactive: false), ct);
    await channel.WriteAsync(payload, ct);
}
```

The delegate runs off the caller's thread and receives a cancellation token for
its lifetime. Marshal UI operations to the app's dispatcher. The native
operation stops at its deadline even if a delegate returns later.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
