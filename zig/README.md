# ALLBlue for Zig

Use Zig 0.14.1. The `allblue` module provides byte streams over BLE, Classic, USB and serial. The independent `allblue_hid` module provides report-oriented HID I/O.

## Build and link

From the repository root, build and test both modules with the native libraries.

```sh
export CARGO_BUILD_JOBS=4
zig build --build-file zig/build.zig test -Dbuild-from-source=true
```

To reuse a native build, set `-Dallblue-lib-dir=/absolute/path/to/lib` or `ALLBLUE_LIB_DIR`. The directory may contain the release libraries or Cargo's `release-ffi` outputs. An explicit directory takes precedence over source compilation. Set `ALLBLUE_BUILD_FROM_SOURCE=1` to enable the same host build from the environment. For cross-compilation, provide libraries built for the target.

Without either override, the build resolves release archives using the SHA-256 pins in `build.zig.zon` and the repository's Python 3 resolver. Release packaging populates the pin block. For a development checkout with empty pins, use source mode or a library directory.

In a consumer's `build.zig.zon`, add a local dependency pointing to this checkout's `zig` directory. Keep the sibling `c/include`, `rust` and `scripts` directories available for the selected build mode. Import the module you need in `build.zig`.

```zig
const sdk = b.dependency("allblue", .{ .target = target, .optimize = optimize });
exe.root_module.addImport("allblue", sdk.module("allblue"));
// For a HID application:
// exe.root_module.addImport("allblue_hid", sdk.module("allblue_hid"));
```

## Byte streams

```zig
const sdk = @import("allblue");

pub fn exchange(path: [:0]const u8, reply: []u8) !void {
    var channel = try sdk.open(.{ .serial = .{ .path = path, .baud_rate = 115200 } });
    defer channel.close();
    try channel.writer().writeAll("status\n");
    try channel.readExact(reply, 2000);
}
```

Endpoint strings are sentinel-terminated. Opening an endpoint builds its C options on the stack. The Zig wrappers for writes, reads, watches and flow parsers use caller buffers and typed context pointers. The native library owns its channel, buffers and registrations. A reader returns EOF after buffered data is drained on disconnect, and returns `error.TimedOut` for a live idle channel. Direct reads return `error.Timeout`.

A watch sees incoming bytes independently of reads and `clearReadBuffer()`. Cancel subscriptions before closing their channel or HID device, and finish concurrent calls before closing. Treat handles and subscriptions as single-owner values. External cancellation drains callbacks. A callback that cancels itself must keep its context alive until active invocations return. Synchronize context shared by callbacks. The same lifetime rules apply to discovery and to a custom flow parser through replacement or channel close.

## Device lists and reports

`ALLBlue.devices(allocator, transport, filter)` returns owned device records. Release the whole list with `ALLBlue.freeDevices(allocator, list)`. An endpoint from `device.toEndpoint()` borrows strings from the record. Discovery callbacks borrow device fields for the duration of the callback. Use `clone(allocator)` and `deinit(allocator)` to retain one.

`ALLBlueHidDevice.devices(allocator, filter)` and `freeDevices` follow the same ownership convention. Pass an entry to `ALLBlueHidDevice.open(info)`. Supply the report ID separately from payload bytes to output and feature writes, including for ID zero. An input read returns `report_id` and `len` and writes the payload to the caller's buffer.
