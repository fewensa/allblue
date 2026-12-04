# .NET and Zig BLE provider tests

Run on Linux with D-Bus, Python with `dbus-next`, .NET 8 or Zig 0.14.1.
Build liballblue with the BLE backend and run either lane.

```sh
cargo build --manifest-path rust/Cargo.toml -j2 -p allblue-ffi
export ALLBLUE_LIB_DIR="$PWD/rust/target/debug"
tests/ble-dotnet-zig/run.sh dotnet
tests/ble-dotnet-zig/run.sh zig
```

Each consumer starts with a passive adapter snapshot, observes off/on changes,
inspects a discovered advertisement, and opens the selected device. The private
BlueZ provider validates a single long GATT read, resolved profile selection,
paced chunk order, and the confirmed prefix after credit exhaustion. For a second writable characteristic the provider checks command and request
frames, cancellation after the first command chunk, and fresh writes following
the cutoff. The IVT
peer sends a synthetic FF03 size announcement and explicit credits. A second
connection enables fallback and the provider checks the complete byte sequence
for duplicates.

The simulator runs without a radio. Android GATT, CoreBluetooth and WinRT
measurements, including the interpretation of a real printer's FF03 size frame,
are tracked separately in [#202](https://github.com/fewensa/allblue/issues/202).
