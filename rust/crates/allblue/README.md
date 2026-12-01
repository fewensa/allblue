# allblue

Open Bluetooth, USB, and serial byte streams through `ALLBlue` (also spelled `AllBlue`). Use `devices` for a snapshot, `discover` for a live watcher, and `open` to connect. Import `ALLBlueDeviceExt` to turn a discovery result into an endpoint.

```rust
use allblue::{ALLBlue, ALLBlueDeviceExt, Result, Transport};

fn list_ports() -> Result<()> {
    for device in ALLBlue::devices(Transport::Serial, None)? {
        println!("{}", device.id);
        let endpoint = device.to_endpoint()?;
        // Pass the selected endpoint to ALLBlue::open.
        drop(endpoint);
    }
    Ok(())
}
```

The default features enable `ble`, `classic`, `usb`, and `serial`. Disable default features to select individual transports. Enable `libusb` for the optional USB backend. With `Transport::All`, unavailable transports are skipped. A request for a specific transport returns its startup error. Drop the discovery watcher or call `stop()` to release its scans.

`Channel::watch` receives its own copy of incoming packets. Pull reads and `stdio()` share the channel's read buffer. Use `stdio_builder()` to configure the read timeout and write mode for a standard I/O handle.

The `async` feature adds `open_async`, stream support for watchers, and futures I/O traits. Await `flush` on a trait writer to observe completion of a buffered write. Message-oriented `write` awaits the entire message. The SDK works with any futures executor.

See the `serial_bufreader`, `usb_sync_print`, and `ble_ivt_async` examples for complete sessions.
