![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue.Hid (.NET)

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![.NET 8.0+](https://img.shields.io/badge/.NET-8.0%2B%20%7C%20NativeAOT-512bd4.svg)](https://www.nuget.org/packages/ALLBlue.Hid)
[![Version](https://img.shields.io/badge/version-0.2.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish (.NET 8+ Standalone HID)**: NativeAOT-compatible discrete `[ReportId + Data]` USB, Bluetooth, and BLE HOGP HID report SDK for `.NET 8+` with zero dependency on `ALLBlue`.

`ALLBlue.Hid` (`namespace AllBlue.Hid`) is the standalone Human Interface Device (HID) report SDK in the **ALLBlue** family. Because HID peripherals exchange discrete, length-framed `Output`, `Input`, and `Feature` packets keyed by an explicit `byte reportId` (`0x00..0xFF`), `ALLBlue.Hid` is packaged independently from the byte-stream [`ALLBlue`](https://www.nuget.org/packages/ALLBlue) library and links only the compact zero-Tokio `liballblue_hid` library.

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **HID** *(Discrete HID reports)* | ✅ | ✅ | ✅ |

---

## Why `ALLBlue.Hid` Is Standalone

| Characteristic | `ALLBlue.Hid` (Anglerfish · Discrete Reports) | [`ALLBlue`](https://www.nuget.org/packages/ALLBlue) (Transport channels) |
| :--- | :--- | :--- |
| **I/O Abstraction** | `ALLBlueHidDevice` (`HidInputReport(byte ReportId, byte[] Data)`) | `ALLBlueChannel : System.IO.Stream` |
| **Operations** | `WriteOutputReportAsync`, `ReadInputReportAsync`, `SendFeatureReportAsync`, `GetFeatureReportAsync` | `WriteAsync`, `ReadAsync`, `ReadExactAsync`, `WriteMode` |
| **AOT & Trimming** | `IsAotCompatible = true` (`LibraryImport`), links only `allblue_hid` | `IsAotCompatible = true` (`LibraryImport`), links `allblue` |
| **Typical Hardware** | Barcode readers, FIDO tokens, POS keypads, custom vendor HID sensors | Thermal/label printers, RFCOMM scanners, USB Bulk & UART devices |

---

## Installation

```sh
dotnet add package ALLBlue.Hid --version 0.2.0
```

### Bundled Native Runtime Identifiers (7 RIDs)

`ALLBlue.Hid` bundles `allblue_hid` native binaries under `runtimes/<rid>/native/` for out-of-the-box `dotnet run` and NativeAOT (`PublishAot=true`) publishing:

| OS | Bundled NuGet RIDs | Native OS HID Stack |
| :--- | :--- | :--- |
| **Windows** | `win-x64`, `win-arm64`, `win-x86` | Win32 `HidD_*` + overlapped report handles (USB, Bluetooth, BLE HOGP) |
| **Linux** (`glibc >= 2.17`) | `linux-x64`, `linux-arm64`, `linux-arm` | Linux `hidraw` / `uhid` |
| **macOS** (`11.0+`) | `osx` (`arm64` + `x86_64` universal2) | `IOHIDManager` |

---

## Architecture & Dual-Queue Report Isolation

Inbound HID `Input` reports are duplicated in native code before reaching .NET. `WatchInputReportsAsync` (`IAsyncEnumerable<HidInputReport>`) uses a native doorbell queue that never steals reports from `ReadInputReportAsync`, and `ClearReadBuffer()` drains only the pull queue:

```text
USB / Bluetooth / BLE HOGP HID Peripheral
  |
  +-- Input Reports ---> [ Native Report Tee ]
  |                            |
  |                            +--> Watch Queue: hid.WatchInputReportsAsync(ct) -> IAsyncEnumerable<HidInputReport>
  |                            |
  |                            +--> Pull Queue:  hid.ReadInputReportAsync(maxBytes, timeout, ct) -> HidInputReport
  |                                              hid.ClearReadBuffer() clears pull queue only
  |
  +-- Output Reports <-- hid.WriteOutputReportAsync(reportId, payload, ct)
  |
  +-- Feature Reports <> hid.SendFeatureReportAsync(reportId, payload, ct)
                         hid.GetFeatureReportAsync(reportId, maxBytes, ct) -> byte[]
```

---

## Quick Start

### Snapshot Enumeration & Framed Report Exchange

```csharp
using AllBlue.Hid;

using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
CancellationToken ct = cts.Token;

// 1. Filter attached HID interfaces by Vendor ID and Usage Page
IReadOnlyList<ALLBlueHidInfo> devices = ALLBlueHidDevice.Devices(
    info => info.Vid == 0x05E0 && info.UsagePage == 0xFF00);

// 2. Open with IAsyncDisposable (`await using`) and exchange reports
await using ALLBlueHidDevice hid = await ALLBlueHidDevice.OpenAsync(devices[0], ct);
hid.ClearReadBuffer();

// Configure device via Feature report 0x02
await hid.SendFeatureReportAsync(0x02, new byte[] { 0x01, 0x05, 0x00, 0x00 }, ct);
byte[] featureConfig = await hid.GetFeatureReportAsync(0x02, maxBytes: 64, ct);

// Send Output report 0x01 (use 0x00 when the HID descriptor has no numbered report IDs)
await hid.WriteOutputReportAsync(0x01, new byte[] { 0xA0, 0x01, 0x00 }, ct);

// Read a single framed Input report
HidInputReport reply = await hid.ReadInputReportAsync(maxBytes: 64, TimeSpan.FromSeconds(2), ct);
Console.WriteLine($"Report 0x{reply.ReportId:X2} ({reply.Data.Length} bytes)");
```

Use an output report when a cancellation or short write needs byte counts.

```csharp
var result = await hid.WriteReportAsync(0x01, payload, onSubmitted: ShowSubmitted);
Console.WriteLine($"{result.Outcome}: {result.ConfirmedBytes} payload bytes at {result.Confirmation}");
```

A cancellation handler can call `hid.CancelWrites()` while the write is pending.
It covers output writes already admitted on this device. Input, feature and
later output reports remain independent. Counts exclude the report ID and
platform padding. A null `SubmittedUnknownBytes` means the backend cannot
measure how many bytes reached submission. Check `ObservesSubmission` to see
whether a whole-report submission callback is possible.

### Live Hotplug Discovery & Continuous `WatchInputReportsAsync`

```csharp
using AllBlue.Hid;

// Stream live HID arrivals; breaking out or cancelling `ct` stops native OS hotplug monitoring
await foreach (ALLBlueHidInfo attached in ALLBlueHidDevice.DiscoverAsync(
    filter: info => info.BusType == HidBus.Usb && info.Vid == 0x05E0,
    ct))
{
    await using ALLBlueHidDevice hid = await ALLBlueHidDevice.OpenAsync(attached, ct);

    await foreach (HidInputReport report in hid.WatchInputReportsAsync(ct))
    {
        Console.WriteLine($"[0x{report.ReportId:X2}] {Convert.ToHexString(report.Data)}");
        break;
    }
    break;
}
```

---

## API Reference (`namespace AllBlue.Hid`)

### Types & Records

- `enum HidBus` — `Unknown (0)`, `Usb (1)`, `Bluetooth (2)`, `BleHogp (3)`
- `sealed record ALLBlueHidInfo(string Id, string Path, ushort Vid, ushort Pid, ushort ReleaseNumber, ushort UsagePage, ushort Usage, HidBus BusType, string? SerialNumber, string? Manufacturer, string? Product, nuint MaxInputReportLength, nuint MaxOutputReportLength, nuint MaxFeatureReportLength)`
- `readonly record struct HidInputReport(byte ReportId, byte[] Data)`
- `sealed class ALLBlueHidException(int status, string message) : IOException` — exposes `int Status` matching the C11 `ALLBLUE_HID_ERR_*` status code (`-1`..`-10`).

### `ALLBlueHidDevice` Members (`IDisposable`, `IAsyncDisposable`)

| Member | Signature | Description |
| :--- | :--- | :--- |
| `Devices` | `static IReadOnlyList<ALLBlueHidInfo> Devices(Func<ALLBlueHidInfo, bool>? filter = null)` | Returns a synchronous snapshot of connected HID interfaces. |
| `DiscoverAsync` | `static IAsyncEnumerable<ALLBlueHidInfo> DiscoverAsync(Func<ALLBlueHidInfo, bool>? filter = null, CancellationToken ct = default)` | Streams live HID hotplug events; stops native discovery on cancellation or `break`. |
| `Open` | `static ALLBlueHidDevice Open(ALLBlueHidInfo info)`<br/>`static ALLBlueHidDevice Open(string idOrPath)` | Synchronously opens a HID device by descriptor or OS identifier/path. |
| `OpenAsync` | `static ValueTask<ALLBlueHidDevice> OpenAsync(ALLBlueHidInfo info, CancellationToken ct = default)`<br/>`static ValueTask<ALLBlueHidDevice> OpenAsync(string idOrPath, CancellationToken ct = default)` | Asynchronously opens a HID device. |
| `WriteOutputReportAsync` | `ValueTask WriteOutputReportAsync(byte reportId, ReadOnlyMemory<byte> payload, CancellationToken ct = default)` | Writes one framed Output report (`reportId` is passed out-of-band, including `0x00`). |
| `ReadInputReportAsync` | `ValueTask<HidInputReport> ReadInputReportAsync(int maxBytes, TimeSpan timeout, CancellationToken ct = default)` | Reads one Input report (`TimeSpan.Zero` polls; `Timeout.InfiniteTimeSpan` waits indefinitely). |
| `SendFeatureReportAsync` | `ValueTask SendFeatureReportAsync(byte reportId, ReadOnlyMemory<byte> payload, CancellationToken ct = default)` | Sends a Feature report (`SET_REPORT`). |
| `GetFeatureReportAsync` | `ValueTask<byte[]> GetFeatureReportAsync(byte reportId, int maxBytes, CancellationToken ct = default)` | Reads a Feature report (`GET_REPORT`) for `reportId`. |
| `WatchInputReportsAsync` | `IAsyncEnumerable<HidInputReport> WatchInputReportsAsync(CancellationToken ct = default)` | Independent push stream of `HidInputReport` frames; stops automatically on `Close()` or `ct`. |
| `ClearReadBuffer` | `void ClearReadBuffer()` | Clears queued reports for `ReadInputReportAsync` without affecting `WatchInputReportsAsync`. |
| `Close` / `Dispose` | `void Close()` / `void Dispose()` / `ValueTask DisposeAsync()` | Idempotently closes the handle, cancels active watchers, and wakes pending reads. |

---

## Native Library Resolution & Environment Overrides

`ALLBlue.Hid` shares the deterministic SHA-256 native resolver and supports local overrides and offline CI builds:

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Loads `allblue_hid.dll` or `liballblue_hid.so`/`.dylib` (or `*_ffi`) from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-hid-ffi` via Cargo (`--profile release-ffi`, using `ALLBLUE_SOURCE_DIR` or parent checkout). |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified native binary cache directory. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download`. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; requires bundled RID assets, `ALLBLUE_LIB_DIR`, source build, or warm cache. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Bounded HID open

```csharp
using var device = await ALLBlueHidDevice.OpenAsync(info, ct,
    retry: new HidOpenRetry(2, TimeSpan.FromMilliseconds(100), TimeSpan.FromSeconds(2)));
```

The timeout covers device lookup, attempts, and delays. Cancelling `ct` wakes
a pending controlled open. Omit `retry` for one attempt.

### HID discovery activity

Use a cancellation token to end a state subscription, including while it awaits another change.

```csharp
bool active = ALLBlueHidDevice.IsDiscovering();
await foreach (bool state in ALLBlueHidDevice.WatchDiscoveryStateAsync(ct))
    UpdateIndicator(state);
```
