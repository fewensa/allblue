# ALLBlue Go SDK

The Go 1.22 module provides byte streams for BLE, Bluetooth Classic, USB, and serial. Import `github.com/fewensa/allblue/go/hid` for HID reports. Each package links its own native library. Building requires cgo and a C compiler.

## Native setup

From the checkout's `go/` directory, stage both host static libraries with:

```sh
ALLBLUE_BUILD_FROM_SOURCE=1 go generate .
go test ./...
```

Source mode uses Cargo's offline cache, the `release-ffi` profile, and four build jobs. Populate the Rust dependency cache first with `cargo fetch --manifest-path ../rust/Cargo.toml`. Linux and macOS source builds also use the repository's static-library slimming script.

The setup command checks these sources in order:

1. `ALLBLUE_LIB_DIR` containing the two release static libraries.
2. `ALLBLUE_BUILD_FROM_SOURCE=1` or `true` for a local checkout.
3. The verified host cache under `ALLBLUE_CACHE_DIR` or the platform user cache.
4. The SDK's SHA-256-pinned release archive, downloaded from GitHub or `ALLBLUE_MIRROR_URL`. Set `ALLBLUE_OFFLINE=1` to require a verified cache hit.

Before release pins are published, use a local library directory or source mode. For an application outside this checkout, install the libraries to a writable directory and pass that path to cgo:

```sh
go run github.com/fewensa/allblue/go/cmd/allblue-setup -out "$PWD/native"
CGO_LDFLAGS="-L$PWD/native" go build ./...
```

The module carries ABI v1 headers. The linker accepts `liballblue` and `liballblue_hid`. When using shared libraries, configure the platform runtime library path as well.

## Serial stream

```go
ch, err := allblue.Open(ctx, serial.Endpoint{Path: "/dev/ttyUSB0", BaudRate: 115200})
if err != nil {
    return err
}
defer ch.Close()

packets := ch.Watch(ctx)
go func() {
    for packet := range packets {
        log.Printf("received %x", packet)
    }
}()

if err := ch.SetDeadline(time.Now().Add(time.Second)); err != nil {
    return err
}
if _, err := ch.Write([]byte("AT\r\n")); err != nil {
    return err
}
reply, err := bufio.NewReader(ch).ReadString('\n')
```

`Watch` and `WatchState` have independent 64-item buffers. They drop new events when full. Reading and clearing the byte stream leaves those subscriptions intact. Cancel the context to stop discovery or unsubscribe. Channel close wakes readers and drains callbacks. A drained disconnected reader returns `io.EOF`.

An expired deadline returns an error matching `os.ErrDeadlineExceeded`. Expiring a write already inside the native driver closes the channel to interrupt it. An already expired deadline prevents a new write. The ABI does not report a partial write count on failure.

For a custom BLE flow, supply `ble.Endpoint.CustomFlow` when opening directly in `allblue.WriteCustomFlow` mode, or call `SetCustomFlow` before the first custom-mode write. The parser runs synchronously on the driver thread. Keep it short and return the credit and MTU updates directly. Avoid blocking on channel operations inside the parser.

## HID reports

`hid.Devices(filter)` and `hid.Discover(ctx, filter)` yield `hid.Info` values for `hid.Open`. Pass the report ID separately from the payload to output and feature calls. `ReadInputReport` returns the ID and byte count. `WatchInputReports` receives an independent copy. A zero read timeout polls and a negative timeout waits until input or close.
