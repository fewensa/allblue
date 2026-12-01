# ALLBlue

Open a BLE, Bluetooth Classic, USB, or serial endpoint as a byte stream.
Platform wheels include the native library. Python 3.9 or later and cffi
are required.

```python
import allblue

with allblue.open(allblue.SerialEndpoint("/dev/ttyUSB0")) as channel:
    channel.write(b"ping")
    reply = channel.read_exact(4, timeout=2.0)
```

Open an asynchronous channel with `await allblue.open_async(endpoint)`.
Data, state, and discovery watchers support either context manager and
iterator protocol. A data watcher receives its own copy of incoming packets,
independent of reads or clearing the channel's read buffer.

```python
async def receive(endpoint):
    async with await allblue.open_async(endpoint) as channel:
        async with channel.watch() as packets:
            async for packet in packets:
                return packet
```

Use a watcher as a context manager or call `close()` when finished.
Each watcher retains the most recent 256 unconsumed events. Contiguous
`bytes`, `bytearray`, and `memoryview` writes borrow the caller's
buffer until the operation completes.

## Native library selection

Set `ALLBLUE_LIB_DIR` to a directory containing a release library or a
Cargo-built FFI library. To build offline from a source checkout, set
`ALLBLUE_BUILD_FROM_SOURCE=1` with the Rust dependencies cached.
Otherwise, the SDK uses its bundled library or a verified release cache.
`ALLBLUE_CACHE_DIR` overrides the cache location and `ALLBLUE_OFFLINE=1`
requires a warm cache. Downloads require a package release pin and are
verified before extraction. A wheel can be built with
`ALLBLUE_LIB_DIR=/path/to/libraries uv build --wheel` from this directory.
