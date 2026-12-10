![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# github.com/fewensa/allblue/go

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Go Reference](https://pkg.go.dev/badge/github.com/fewensa/allblue/go.svg)](https://pkg.go.dev/github.com/fewensa/allblue/go)
[![Go 1.22+](https://img.shields.io/badge/Go-1.22%2B-00add8.svg)](https://github.com/fewensa/allblue/tree/main/go)

> **ALLBlue Marine Codename — The Legendary Sea (Go `io.ReadWriteCloser`)**: BLE, Bluetooth Classic, USB, Serial, and standalone HID for Go `1.22+` with `context.Context`, `SetDeadline`, and SHA-256 verified static `cgo` staging.

`github.com/fewensa/allblue/go` is the idiomatic Go SDK for **ALLBlue**, linking a compact zero-Tokio native core. The root `allblue` package exposes `Open`, `Devices`, `Discover`, and `DiscoverNet` and a concurrency-safe `*Channel` that implements `io.ReadWriteCloser` alongside `net.Conn`-style `SetDeadline` / `SetReadDeadline` / `SetWriteDeadline` (`os.ErrDeadlineExceeded`). Discrete HID report hardware lives in the companion `github.com/fewensa/allblue/go/hid` subpackage.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | — | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | — | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | — | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

## Bounded open

```go
channel, err := allblue.Open(ctx, endpoint, allblue.OpenOptions{
    Retry: &allblue.OpenRetry{MaxAttempts: 2, Delay: 300 * time.Millisecond, Timeout: 8 * time.Second},
})
if err != nil { return err }
defer channel.Close()
```

The timeout includes preparation and retry waits. A shorter context deadline wins. Set `Interactive: true` only when the caller can request access.

## Discovery activity

Pass a transport to observe its current activity and subsequent changes. Cancel the context to release the watcher.

```go
ctx, cancel := context.WithCancel(parent)
defer cancel()
states, err := allblue.WatchDiscoveryState(ctx, allblue.TransportNet)
if err != nil { return err }
for active := range states { showDiscovering(active) }
```

Use `allblue.IsDiscovering(allblue.TransportAll)` for a snapshot across transports.

## Network channels and discovery

Import `github.com/fewensa/allblue/go/net` for `OpenTCP`, `OpenUDP`, and `Discover`.
Supply the host and port in a `TcpEndpoint` or `UdpEndpoint`. A `NetDiscoveryOptions`
can contain UDP probes, mDNS service types, and TCP candidates. Cancel the discovery
context to stop it. A discovered device's `ToEndpoint()` preserves its network binding.
For a direct device hotspot, `WifiHotspot{}.Connect(config)` returns a session with
the OS-reported gateway and binding in `Info`. Call `Close()` to release it.

---

## Companion Subpackages

| Marine Codename | Hardware Bus | Go Import Path | Purpose |
| :--- | :--- | :--- | :--- |
| *Core Stream Hub* | Unified Streams | `github.com/fewensa/allblue/go` | `Open`, `Devices`, `Discover`, `*Channel`, `WriteMode`, `CustomFlowConfig`, errors |
| **Flying Fish** | **BLE** *(GATT Central)* | `github.com/fewensa/allblue/go/ble` | `ble.Endpoint`, `Profile` (`ProfileAuto`, `ProfileIvtFF00`, `ProfileFscUART`, `ProfileCustom`) |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `github.com/fewensa/allblue/go/classic` | `classic.Endpoint` (`DeviceID`, `SPPUUID`, `MFiProtocol`, `Secure`) |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `github.com/fewensa/allblue/go/usb` | `usb.Endpoint` (`VID`, `PID`, `BackendAuto`, `BackendUsbPrint`, `BackendWinUSB`, `BackendLibusb`) |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `github.com/fewensa/allblue/go/serial` | `serial.Endpoint` (`Path`, `BaudRate`, `DataBits`, `Parity`, `StopBits`, `FlowControl`) |
| **Dolphin** | **Net** | `github.com/fewensa/allblue/go/net` | Raw TCP/UDP and parameterized UDP/mDNS discovery |
| **Anglerfish** *(HID)* | **HID** *(Discrete Reports)* | `github.com/fewensa/allblue/go/hid` | Standalone report I/O (`hid.Devices`, `hid.Discover`, `hid.Open`, `*hid.Device`) |

---

## Installation & `allblue-setup` Native Library Staging

Add the Go module to your `go.mod`:

```sh
go get github.com/fewensa/allblue/go@v0.2.11
```

Because Go's module cache (`$GOMODCACHE`) is read-only, `cmd/allblue-setup` downloads, SHA-256 verifies, and stages the slim static libraries (`liballblue.a` and `liballblue_hid.a`) into a writable directory for `cgo`:

```sh
# 1. Stage SHA-256 verified static archives for the current GOOS/GOARCH
go run github.com/fewensa/allblue/go/cmd/allblue-setup@v0.2.11 -out ./third_party/allblue

# 2. Build or test with CGO_LDFLAGS pointing at the staged directory
CGO_LDFLAGS="-L$(pwd)/third_party/allblue" go build ./...
```

- **Linux System Dependency**: BlueZ BLE links against `libdbus-1` (`apt install libdbus-1-dev` / `dnf install dbus-devel`).
- **Repository Checkouts**: Inside the `go/` directory of an ALLBlue checkout, `go generate ./...` stages directly into `internal/ffi/lib/<GOOS>_<GOARCH>`, so `go test -race ./...` works without setting `CGO_LDFLAGS`.

### Prebuilt Static Archive Coverage

| `GOOS` | `GOARCH` | Verified Release Archive | Native OS Drivers |
| :--- | :--- | :--- | :--- |
| `linux` | `amd64`, `arm64`, `arm` | `linux-{x86_64-gnu,aarch64-gnu,armv7-gnueabihf}.tar.gz` | BlueZ D-Bus, BlueZ RFCOMM, `usbfs` / `libusb`, `termios`, `hidraw` |
| `darwin` | `arm64`, `amd64` | `macos-universal.tar.gz` | CoreBluetooth, IOBluetooth / MFi EA, IOKit / `libusb`, `termios`, `IOHIDManager` |
| `windows` | `amd64`, `arm64`, `386` | `windows-{x86_64,aarch64,i686}.zip` | WinRT BLE, Winsock RFCOMM, `usbprint.sys` + WinUSB + `libusb`, Win32 COM & HidD |

---

## Architecture & Broadcast-Tee Channel Flow

Inbound hardware packets fan out in native code before entering Go. Push channels (`ch.Watch(ctx)`) and `io.Reader` pulls (`ch.Read`, `ch.ReadExact`, `bufio.Reader`) read from independent queues and never steal bytes from one another:

```text
Hardware Endpoint (ble.Endpoint | classic.Endpoint | usb.Endpoint | serial.Endpoint | net.TcpEndpoint | net.UdpEndpoint)
  |
  +-- Inbound RX --> [ Native Broadcast-Tee ]
  |                        |
  |                        +--> Track A: ch.Watch(ctx) <-chan []byte
  |                        |             ch.WatchPackets(ctx) <-chan Packet
  |                        |             ch.WatchState(ctx) <-chan ConnectionState
  |                        |
  |                        +--> Track B: ch.Read(p) / ch.ReadExact(p) / ch.TryRead(p)
  |                                      ch.ClearReadBuffer() flushes Track B only
  |
  +-- Outbound TX <- ch.Write(p) / ch.WriteWithMode(p, mode)
                       WriteDefault (0) | WriteSinglePacket (1) | WriteChunked (2)
                       WriteIvtFF03 (3) | WriteCustomFlow (1000)
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. It reports the concrete transports available in the linked library on this OS.

```go
available := allblue.SupportedTransports()
showUSB := allblue.SupportsTransport(allblue.TransportUsb)
```

## Quick Start

### Discovery, `Open`, `bufio.Reader`, and Deadlines

```go
package main

import (
	"bufio"
	"context"
	"errors"
	"os"
	"strings"
	"time"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

func run(ctx context.Context, payload []byte) error {
	// 1. Live BLE discovery — cancelling scanCtx stops the underlying OS Bluetooth scan
	scanCtx, stopScan := context.WithTimeout(ctx, 3*time.Second)
	defer stopScan()
	devCh, err := allblue.Discover(scanCtx, allblue.TransportBle, func(d allblue.ALLBlueDevice) bool {
		return strings.HasPrefix(d.Name, "PRT-")
	})
	if err == nil {
		for dev := range devCh {
			ep, _ := dev.ToEndpoint()
			_ = ep
			stopScan()
		}
	}

	// 2. USB Bulk / Printer write (auto-probes usbprint.sys -> WinUSB -> libusb on Windows)
	uCh, err := allblue.Open(ctx, usb.Endpoint{
		VID:     0x0FE6,
		PID:     0x811E,
		Backend: usb.BackendAuto,
	})
	if err != nil {
		return err
	}
	defer uCh.Close()
	if _, err := uCh.Write(payload); err != nil {
		return err
	}

	// 3. Serial UART with standard library bufio.Reader + SetReadDeadline
	sCh, err := allblue.Open(ctx, serial.Endpoint{
		Path:        "/dev/ttyUSB0",
		BaudRate:    115200,
		DataBits:    8,
		Parity:      serial.ParityNone,
		StopBits:    1,
		FlowControl: serial.FlowRTSCTS,
	})
	if err != nil {
		return err
	}
	defer sCh.Close()

	_ = sCh.ClearReadBuffer()
	_, _ = sCh.Write([]byte("AT+VER?\r\n"))
	_ = sCh.SetReadDeadline(time.Now().Add(2 * time.Second))

	line, err := bufio.NewReader(sCh).ReadString('\n')
	if errors.Is(err, os.ErrDeadlineExceeded) {
		return err
	}
	_ = line
	return nil
}
```

### BLE Flow Control (`WriteIvtFF03` & `CustomFlowConfig`)

```go
package main

import (
	"context"
	"encoding/binary"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/ble"
)

func sendWithCustomFlow(ctx context.Context, payload []byte) error {
	ch, err := allblue.Open(ctx, ble.Endpoint{
		DeviceID:          "AA:BB:CC:DD:EE:FF",
		Profile:           ble.ProfileCustom,
		ServiceUUID:       "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
		WriteUUID:         "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
		NotifyUUID:        "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
		FlowUUID:          "6e400004-b5a3-f393-e0a9-e50e24dcca9e",
		WriteWithResponse: ble.WriteWithoutResponse,
		WriteMode:         allblue.WriteCustomFlow,
	})
	if err != nil {
		return err
	}
	defer ch.Close()

	err = ch.SetCustomFlow(allblue.CustomFlowConfig{
		InitialCredits: 4,
		InitialMTU:     180,
		ParsePacket: func(pkt []byte) allblue.FlowDecision {
			if len(pkt) >= 4 && pkt[0] == 0xA5 {
				return allblue.FlowDecision{
					CreditDelta: int32(pkt[1]),
					NewMTU:      int32(binary.LittleEndian.Uint16(pkt[2:4])),
				}
			}
			return allblue.FlowDecision{}
		},
	})
	if err != nil {
		return err
	}
	return ch.WriteWithMode(payload, allblue.WriteCustomFlow)
}
```

### Discrete HID Reports (`github.com/fewensa/allblue/go/hid`)

```go
package main

import (
	"context"
	"time"

	"github.com/fewensa/allblue/go/hid"
)

func runHid(ctx context.Context) error {
	list, err := hid.Devices(func(i hid.Info) bool {
		return i.VID == 0x05E0 && i.UsagePage == 0xFF00
	})
	if err != nil || len(list) == 0 {
		return err
	}
	dev, err := hid.Open(list[0])
	if err != nil {
		return err
	}
	defer dev.Close()

	watchCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	reports := dev.WatchInputReports(watchCtx)
	_ = reports

	if err := dev.SendFeatureReport(0x02, []byte{0x01, 0x05}); err != nil {
		return err
	}
	feat := make([]byte, 64)
	_, _ = dev.GetFeatureReport(0x02, feat)

	_, _ = dev.WriteOutputReport(0x01, []byte{0xA0, 0x01, 0x00})
	inBuf := make([]byte, 64)
	reportID, n, err := dev.ReadInputReport(inBuf, 2*time.Second)
	_, _ = reportID, n
	return err
}
```

---

## API Reference Overview

### Global Functions & `*Channel` (`ALLBlueChannel`)

| Function / Method | Signature | Semantics |
| :--- | :--- | :--- |
| `allblue.Open` | `(ctx context.Context, ep Endpoint) (*Channel, error)` | Opens channel; `ctx` deadline bounds connect/open timeout and cancels cleanly. |
| `allblue.Devices` | `(t Transport, filter func(ALLBlueDevice) bool) ([]ALLBlueDevice, error)` | Returns a filtered hardware snapshot; `d.ToEndpoint()` builds an `Endpoint`. |
| `allblue.Discover` | `(ctx context.Context, t Transport, filter func(ALLBlueDevice) bool) (<-chan ALLBlueDevice, error)` | Streams live discoveries until `ctx` is canceled. |
| `(*Channel).State` / `MaxPacketSize` | `State() ConnectionState` · `MaxPacketSize() int` | Current connection state (`StateConnecting`..`StateDisconnected`) and packet size. |
| `(*Channel).DisconnectReason` | `() *DisconnectReason` | First observed terminal cause. It is available on the disconnected event and retained after close. |
| `(*Channel).Write` / `WriteWithMode` | `Write(p []byte) (int, error)` · `WriteWithMode(p []byte, mode WriteMode) error` | Sends `p`; returns `io.ErrClosedPipe` when closed or `ErrTimeout` on write deadline. |
| `(*Channel).WriteReport` / `CancelWrites` | `WriteReport(p []byte, onSubmitted func(), options ...WriteOptions) (WriteReport, error)` · `CancelWrites() error` | Returns observable progress even on failure. Cancels active and queued writes, and accepts subsequent writes on a live channel. |
| `(*Channel).Read` / `ReadExact` / `TryRead` | `Read(p []byte) (int, error)` · `ReadExact(p []byte) error` · `TryRead(p []byte) (int, error)` | `Read` maps disconnect to `io.EOF`; `ReadExact` uses `io.ReadFull`; `TryRead` never blocks. |
| `(*Channel).ClearReadBuffer` | `() error` | Flushes Track B pull buffer without affecting `Watch(ctx)`. |
| `(*Channel).Watch` / `WatchState` | `Watch(ctx) <-chan []byte` · `WatchState(ctx) <-chan ConnectionState` | Independent Track A subscriptions closed automatically on disconnect or `ctx.Done()`. |
| `(*Channel).SetCustomFlow` | `(config CustomFlowConfig) error` | Installs, replaces, or clears (`ParsePacket: nil`) custom flow control. |
| `(*Channel).SetDeadline` | `SetDeadline(t)` · `SetReadDeadline(t)` · `SetWriteDeadline(t) error` | Dynamic deadlines that wake in-flight reads and writes (`ErrTimeout == os.ErrDeadlineExceeded`). |
| `(*Channel).Close` | `() error` | Safe concurrent close; wakes blocked goroutines and releases native handles once. |

`WriteReport(payload, nil)` returns the number of confirmed and unsent bytes.
`SubmittedUnknownBytes` is nil if the backend cannot measure that count. A non-nil
submission callback runs once before return when the backend observes submission of
the whole payload. Confirmation describes the driver, OS, or peer acknowledgement
that ALLBlue observed. For a targeted BLE write, pass a `WriteOptions` value with
`CharacteristicUUID` and an optional `WithResponse` override.

Open a caller-managed connection with `allblue.Open(ctx, allblue.CustomEndpoint{Driver: driver})`.
The driver supplies byte I/O and an attachment-specific event sink. Choose
`DriverDatagram` for datagram framing. Drivers that also implement `CustomGatt`
expose the regular `channel.BLE()` capability.

By default, channel close detaches the sink and preserves the caller's connection.
`DriverTransferred` requires `io.Closer` and accepts ownership when attach starts.
If open fails or returns before an in-flight attach finishes, ALLBlue detaches
after it settles and also closes a transferred driver. An attachment is attempted once.

### Error Sentinels (`errors.Is`)

Native failures return `*allblue.Error{Code, OSError, Message}`, which unwraps to standard sentinels: `ErrInvalidArg`, `ErrNotFound`, `ErrPermission`, `ErrTimeout` (`os.ErrDeadlineExceeded`), `ErrDisconnected`, `ErrPacketTooBig`, `ErrUnsupported`, and `ErrBusy`.

---

## Resolver Environment Variables (`cmd/allblue-setup`)

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Stages `liballblue.a` / `liballblue_hid.a` (or `*_static.lib` on Windows) from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-ffi` and `allblue-hid-ffi` from `-root` via Cargo (`--profile release-ffi`). |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified archive cache directory. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download`. |
| `ALLBLUE_OFFLINE=1` | Requires `ALLBLUE_LIB_DIR`, source build, or a verified local cache hit. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

For a live TCP channel, `info, err := ch.NetInfo()` reads the socket's actual
`LocalIP`, `LocalPort`, `RemoteIP` and `RemotePort`. The returned copy remains
usable after close. Querying a closed channel returns `ErrDisconnected`.

### BLE observations and GATT

`ble.GetAdapterState(ctx)` reads adapter state and `ble.WatchAdapterState(ctx)` emits the initial state and distinct changes. Cancel the context to release the observer. Discovered BLE details include optional `Address`, `LocalName` and `TxPowerDBm`, copied `ServiceData`, and ordered `ManufacturerRecords`, alongside the legacy single-record fields.

```go
ep := ble.Endpoint{
    DeviceID: device.ID,
    ProfileCandidates: []ble.ProfileCandidate{{
        Service: ble.Prefix("0000fff0"), Write: ble.Exact("fff1"),
    }},
    PreferredMTU: 247, WriteStallTimeout: 3 * time.Second,
    InterChunkDelay: 8 * time.Millisecond,
}
ch, err := allblue.Open(ctx, ep)
if err != nil { return err }
defer ch.Close()
profile, err := ch.ProfileInfo()
if err != nil { return err }
status, err := ch.ReadCharacteristic(ctx, "2a19", "180f", 2*time.Second)
if err != nil { return err }
log.Printf("write=%s status=%x", profile.WriteUUID, status)
```

`ch.BLE()` narrows a channel opened from a BLE endpoint. `ch.MTU()` returns separate ATT, platform, peer and effective limits. `ch.WatchMTU(ctx)` returns an unsupported error on backends without observable changes. A credit timeout stops the write by default. Set `IVTFallbackOnCreditTimeout` to send only the unsent suffix.

To receive a terminal HID monitor error, use the result channel from `DiscoverWithErrors` after the arrival stream closes.

```go
devices, failures, err := hid.DiscoverWithErrors(ctx, nil)
if err != nil { return err }
for device := range devices {
    fmt.Println(device.Path)
}
return <-failures
```

### Standalone HID open retry

`device.WriteReport(reportID, payload, onSubmitted)` returns output progress even
when the write fails. Byte counts exclude the report ID and any platform padding.
`device.CancelWrites()` cuts off admitted output while reads and feature
reports stay available.

Use `hid.OpenContext(ctx, selected, hid.OpenRetry{MaxAttempts: 2, Delay: 100 * time.Millisecond, Timeout: 2 * time.Second})`
to bound acquisition of the selected collection. `hid.Open(selected)` makes a
single attempt. An Android host can use `hid.OpenAndroidFD` after authorizing
the exact USB device. It retains ownership of its original descriptor.

### HID discovery activity

A standalone HID state watcher sends the current state when it opens. Cancel its context to release it.

```go
ctx, stop := context.WithCancel(context.Background())
defer stop()
states, err := hid.WatchDiscoveryState(ctx)
if err != nil { return err }
active := <-states
fmt.Println(active)
```

### Interface-bound UDP discovery

For delayed printer discovery, select an address from `net.Interfaces(ctx)`.
This example uses the `github.com/fewensa/allblue/go/net` package and the
printer protocol's request bytes and reply validator.

```go
rows, err := net.Interfaces(ctx)
if err != nil { return err }
for _, row := range rows {
    if row.Bind.LocalIP != selectedAddress { continue }
    scan, cancel := context.WithCancel(ctx)
    defer cancel()
    devices, err := net.Discover(scan, net.NetDiscoveryOptions{
        Bind: row.Bind, StopUDPOnFirstMatch: true,
        Filter: func(n net.NetDetail) bool { return isPrinterReply(n.RawProbeResponse) },
        UdpProbes: []net.UdpProbeSpec{
            {Target: net.DirectedBroadcast, Host: "192.168.4.0/24", Port: port, Payload: query, IntervalMS: 1000},
            {Target: net.DirectedBroadcast, Host: "192.168.5.0/24", Port: port, Payload: query, IntervalMS: 1000, StartAfterMS: 300},
            {Target: net.HostSweep, Host: "192.168.4.0/28", MaxHosts: 14, Port: port, Payload: query, IntervalMS: 100, StartAfterMS: 700},
        },
    })
    if err != nil { return err }
    for device := range devices { usePrinter(device) }
    break
}
```

The first accepted UDP reply cancels remaining UDP sends. Other configured
sources continue until completion or context cancellation. Set `OnError` on
the options to receive a witnessed asynchronous transport failure.

On Android, acquire an explicit process route for networking code that owns
its own sockets. Pass `ProcessNetworkTarget{Binding: &selected}` to reuse an OS
network, or supply a Wi-Fi configuration as below. Keep the lease until all
third-party operations finish. Inspect a close error and retry restoration.

```go
route, err := net.AcquireProcessNetwork(ctx, net.ProcessNetworkTarget{Wifi: &wifi, Interactive: true})
if err != nil { return err }
defer route.Close()
return discoverWithExistingSDK(ctx)
```

### Classic accessory preparation

`classic.WatchAccessories(ctx)` reports ExternalAccessory attachments and removals on macOS. Close the watcher or cancel its context when observation ends. After the picker succeeds on an iOS build with an ExternalAccessory native library, query `allblue.Devices(allblue.TransportClassic, nil)` and pass the exact app-selected ID and declared MFi protocol to the normal open path. The distributed Go archives include macOS and desktop targets. The native picker returns `ErrUnsupported` on macOS and other non-iOS hosts.

```go
watch, err := classic.WatchAccessories(ctx)
if err != nil {
    return err
}
defer watch.Close()
// Read and handle attachment changes in the app's observer goroutine with watch.Next().
if err := classic.ShowAccessoryPicker(ctx); err != nil {
    return err
}
matches, err := allblue.Devices(allblue.TransportClassic, func(d allblue.Device) bool {
    return d.ID == selectedID
})
if err != nil || len(matches) != 1 {
    return fmt.Errorf("selected accessory is unavailable (matches %d, snapshot error %v)", len(matches), err)
}
channel, err := allblue.Open(ctx, classic.Endpoint{DeviceID: matches[0].ID, MFiProtocol: declaredProtocol})
if err != nil {
    return err
}
defer channel.Close()
```

Declare the MFi string in `UISupportedExternalAccessoryProtocols` for the host app. A direct RFCOMM server channel is configured separately with `classic.Endpoint.RFCOMMChannel`.

### Check and request access

Use `AccessStatus` for background readiness checks. Gate `RequestAccess` or `Interactive: true` on a user action. `AccessRequiresOperation` means the OS can ask for consent only while performing the actual scan or open.

```go
request := allblue.OpenAccessRequest(endpoint)
status, err := allblue.AccessStatus(ctx, request)
if err != nil {
    return err
}
defer status.Close()
showStatus(status.Status)

// In the user's Authorize action, use the exact returned endpoint.
prepared, err := allblue.RequestAccess(ctx, request)
if err != nil {
    return err
}
defer prepared.Close()
if prepared.Status == allblue.AccessReady && prepared.Endpoint != nil {
    channel, err := allblue.OpenWithOptions(ctx, prepared.Endpoint, allblue.OpenOptions{Interactive: false})
    if err != nil {
        return err
    }
    defer channel.Close()
}
```

Use `DiscoverAccessRequest(transport)` before `DiscoverWithOptions` when authorizing a scan separately. Use `SelectAccessRequest(template)` when the host can choose a first-time device. The native backend determines supported operations and readiness.

### Scoped Classic pairing

Use `PairAccessRequest` with no handler for system-owned pairing. BlueZ, WinRT
and macOS IOBluetooth can use a handler for a single pairing request. Android
bonding and Apple ExternalAccessory use host UI. Supplying a handler there
returns `AccessUnsupported`. The app can use the host-default flow or, on iOS,
the [ExternalAccessory picker](#classic-accessory-preparation).

```go
request := allblue.PairAccessRequest(classic.Endpoint{DeviceID: selectedID}).
    WithPairing(allblue.PairingOptions{Handler: func(ctx context.Context, prompt allblue.PairingPrompt) (allblue.PairingReply, error) {
        switch prompt.Kind {
        case allblue.PairingRequestPIN:
            pin, err := ui.RequestPIN(ctx, prompt.DeviceID)
            return allblue.SupplyPairingPIN(pin), err
        case allblue.PairingConfirm:
            if ui.Confirm(ctx, prompt.DeviceID, prompt.Passkey) {
                return allblue.AcceptPairing(), nil
            }
            return allblue.RejectPairing(), nil
        case allblue.PairingDisplayPIN:
            ui.ShowPIN(prompt.DeviceID, prompt.DisplayPIN)
            return allblue.AcceptPairing(), nil
        default:
            return allblue.RejectPairing(), nil
        }
    }})
status, err := allblue.AccessStatus(ctx, request)
if err != nil {
    return err
}
defer status.Close()
ui.ShowPairingStatus(status.Status)

// In the user's Pair action.
paired, err := allblue.RequestAccess(ctx, request)
if err != nil {
    return err
}
defer paired.Close()
if paired.Status == allblue.AccessReady && paired.Endpoint != nil {
    channel, err := allblue.OpenWithOptions(ctx, paired.Endpoint, allblue.OpenOptions{})
    if err != nil {
        return err
    }
    defer channel.Close()
}
```

The handler receives a context that ends with the pairing operation. Marshal UI
work to the application's UI thread. A response after cancellation or timeout
cannot resume the operation.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
