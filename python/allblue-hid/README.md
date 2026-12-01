# ALLBlue HID

Use this standalone package to work with discrete input, output, and feature
reports. Report IDs are separate from payload bytes, including report ID zero.

```python
from allblue_hid import ALLBlueHidDevice

devices = ALLBlueHidDevice.devices(filter=lambda info: info.usage_page == 0xff00)
if devices:
    with ALLBlueHidDevice.open(devices[0]) as device:
        with device.watch_input_reports() as reports:
            device.write_output_report(2, b"ping")
            report_id, data = next(reports)
```

Input report and discovery watchers support sync and async iteration.
Use them with `with` or `async with`, or call `close()` when finished.
Each subscription retains up to 256 unconsumed events. Reading an input
report directly from the device is independent of every watcher.

## Native library selection

Set `ALLBLUE_LIB_DIR` to a directory containing a release library or a
Cargo-built FFI library. To build offline from a source checkout, set
`ALLBLUE_BUILD_FROM_SOURCE=1` with the Rust dependencies cached.
Otherwise, the SDK uses its bundled library or a verified release cache.
`ALLBLUE_CACHE_DIR` overrides the cache location and `ALLBLUE_OFFLINE=1`
requires a warm cache. Downloads require a package release pin and are
verified before extraction. A wheel can be built with
`ALLBLUE_LIB_DIR=/path/to/libraries uv build --wheel` from this directory.
