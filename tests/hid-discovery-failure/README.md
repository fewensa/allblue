# HID discovery failure

Run the standalone HID public consumers against a Linux fixture that registers a monitor and reports a terminal I/O error. Unrelated HID functions come from the supplied production library. Build tools must be on PATH, and Python needs CFFI. Run a subset by passing only its language names.

```sh
ALLBLUE_LIB_DIR=/path/to/native/lib tests/hid-discovery-failure/run.sh go python swift dotnet zig
```

Build the Node HID package and pass `node` to the same runner to exercise
the Node standalone consumer.

The ordinary SDK tests use the real host arrival monitor. The fixture exercises the terminal error at the SDK boundary independently of physical devices.
