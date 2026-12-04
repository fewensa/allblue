# Published SDK consumer checks

The release workflow verifies each registry, native archive and checksum, then runs the **Published SDK consumers** workflow. Each job installs an exact public version into an empty consumer project, exercises public I/O, and uploads its receipt and resolution records. A manual dispatch of the consumer workflow repeats these checks without publishing.

On Linux, run a single job locally using the same toolchain as the workflow.

```sh
tests/published-consumer/run.sh 0.2.5 python "$(mktemp -d)"
FLUTTER_DEVICE=linux xvfb-run -a bash tests/published-consumer/run.sh 0.2.5 dart "$(mktemp -d)"
```

| Lane | Resolution and exercised behavior |
| --- | --- |
| `rust` | Exact crates.io dependency with the network and async features. Both sync and async channels exchange bytes. |
| `c_cpp` | Verified GitHub native archive, shipped C header and C++ headers from the matching tag. C11, C++17 RAII and C++17 without exceptions each exchange bytes. |
| `dart` | Exact pub.dev umbrella and Flutter plugin in a fresh Flutter desktop project. The integration test loads the bundled native library and exchanges bytes. |
| `go` | Exact public Go module and its native setup command. The executable links the staged static library. |
| `python` | Exact PyPI wheel in a fresh virtual environment. Both sync and async channels use its bundled shared library. |
| `ts-node` | Exact npm umbrella, Node addon and pinned native library. |
| `ts-web` | Public npm browser exports and shipped WASM in Chromium. BLE, USB, serial and HID use the CDP and W3C simulator fixtures. |
| `ts-miniapp` | Both public npm entry points with default WeChat, UniApp and Taro namespaces and injected hosts. All host test suites from the matching tag run against installed npm exports. The receipt lists the suites and tag commit. The JUnit artifact records the individual access, discovery, channel, GATT and network cases available in that release. |
| `jvm` | Exact Java and Kotlin coordinates from the anonymous Maven repository, with the published JNI artifact. Both facades exchange bytes. |
| `zig` | Public Zig module from the exact Git tag linked to the checksum-verified native release archive. |
| `dotnet` | Exact NuGet dependency with its bundled runtime asset. The consumer uses asynchronous open, write, read and disposal. |
| `swift` | Exact SwiftPM distribution mirror tag and binary XCFramework, exercised on macOS. |

Starting with 0.2.6, Rust sync/async, C/C++, Flutter on Linux, Go, Python sync/async and Node also run BLE clients against the installed package and the tagged Linux Bluetooth simulator. For a local replay, the consumer builds the simulator with two Cargo jobs.

The JVM, .NET and Zig consumers also run the matching tag’s public BLE clients against a private BlueZ D-Bus service. The provider checks the long read, paced chunks and exact IVT delivery. Each receipt records the fixture commit and the callers that passed.

The native checks use a loopback TCP peer that verifies byte 0x41 and returns 0x42. The consumer must read the reply and close. A receipt records the host, fixture and hashes of the relevant installed artifacts. The Rust receipt hashes the executable built from the resolved crates. MiniApp records mocked host behavior.

Keep the run URL, receipt and lockfile with the release evidence in issue #211. Record the separate source-contract runs, physical results with device and firmware identity, and downstream revision, resolved package and actual transport operation for each adopting consumer.
