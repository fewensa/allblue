# ALLBlue for Java 11

The desktop and HID SDKs use the same JNI module. The stream interfaces and endpoint builders live in `io.allblue.core`. HID applications can use `allblue-hid` and `allblue-jni` alone. All four modules use only the JDK at runtime.

## Build and test

Use JDK 17 for Gradle, a C11 compiler, CMake with JNI headers, and the repository Rust toolchain. Java libraries target Java 11. The JNI JAR contains the bridge for the host OS and architecture on which it was built. Build on each deployment platform. The Linux serial integration test also needs Python 3 and a working PTY.

From the repository root:

```sh
export CARGO_BUILD_JOBS=4
(cd rust && cargo build --release -p allblue-ffi -p allblue-hid-ffi)
ALLBLUE_LIB_DIR="$PWD/rust/target/release" jvm/gradlew --max-workers=4 -p jvm check assemble
```

## Load native libraries

1. Set `ALLBLUE_LIB_DIR` or the JVM property `allblue.lib.dir` to an existing native library directory. Both release and Cargo `_ffi` filenames are accepted.
2. With `ALLBLUE_BUILD_FROM_SOURCE=1`, launch from within a source checkout to build the required crate offline.
3. Otherwise the loader verifies the shared library against the `.complete` marker in the versioned platform cache. Override the cache location with `ALLBLUE_CACHE_DIR`. Set `ALLBLUE_OFFLINE=1` to require a warm cache.
4. A cache miss takes a file lock, verifies the release archive against `io/allblue/native-hashes.properties`, extracts the selected library, and atomically publishes the library and marker. `ALLBLUE_MIRROR_URL` overrides the release download base. An empty pin registry requires an explicit library directory, source build, or verified warm cache.

## Stream I/O

```java
try (ALLBlueChannel channel = ALLBlue.open(SerialEndpoint.builder("/dev/ttyUSB0").build())) {
    channel.write(new byte[]{1, 2, 3});
    byte[] reply = channel.readExact(3, Duration.ofSeconds(2));
}
```

Import `io.allblue.java.ALLBlue`, `io.allblue.core.ALLBlueChannel`, `io.allblue.core.endpoint.SerialEndpoint`, and `java.time.Duration` for this example.

Array slices and buffers transfer only their selected ranges. Successful buffer operations advance the position by the byte count. Direct buffers use their native address. Keep async buffers and their positions exclusively owned by the operation until its future completes.

Each watch receives its own ordered stream of events. A listener can cancel its subscription. Closing a stream adapter also closes its channel. Custom-flow parsers run synchronously on the native callback thread and should return a decision promptly.

## HID reports

Open an enumerated `ALLBlueHidInfo` with `ALLBlueHidDevice.open(info)`. Output and feature methods take the report ID separately from the payload, including ID zero. Each input read returns a `HidInputReport` with separate `reportId()` and `data()` values.
