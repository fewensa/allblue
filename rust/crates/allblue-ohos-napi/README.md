# ALLBlue HarmonyOS Node-API bridge

The crate builds `liballblue_ohos_napi.so` for `aarch64-unknown-linux-ohos` and `x86_64-unknown-linux-ohos`. Configure Cargo and the C compiler for the corresponding OHOS NDK target, and set `ALLBLUE_OHOS_LIB_DIR` to the directory containing the target's `liballblue.so` and `liballblue_hid.so`. Build with Cargo's `--target` option and package the three libraries as described in [the platform host README](../../../platforms/ohos/README.md).

The addon registers the same v1 host dispatcher with both native libraries. Requests copy C input before entering the ArkTS runtime through a thread-safe function. Replies retain their buffers until the calling native thread emits the result. Kit callbacks never run on an ALLBlue I/O worker. SDK operations run off the ArkTS runtime. Blocking I/O uses bounded native workers and thread-safe completion so runtime cleanup can close channels and wake readers. Close jobs have their own capacity.

Use a channel's numeric handle only in the runtime that opened it. Close channel, HID, and process network resources explicitly. Use `unsubscribe` for each subscription. Snapshot and cancellation helpers can run synchronously. Subscriptions have bounded queues sized by `queueCapacity`.

The following commands exercise the host relay and, on Linux, the Node-API marshaler using the local core and HID libraries.

```sh
cargo test --manifest-path rust/Cargo.toml -p allblue-ohos-napi
cargo build --manifest-path rust/Cargo.toml -p allblue-ffi -p allblue-hid-ffi
rust/crates/allblue-ohos-napi/tests/run-host.sh rust/target/debug
```
