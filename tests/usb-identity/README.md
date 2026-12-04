# Exact USB selector fixture

On Linux, run `tests/usb-identity/run.sh <lane>` for each of `c`, `cpp`, `go`,
`python`, `dart`, `node`, `jvm`, `zig`, and `dotnet`. Each lane opens two
synthetic Windows PnP IDs through the public SDK. Both devices have the same VID,
PID, and interface number. Each returns its own receipt byte. Closing A removes
A. Reopening its retained endpoint must fail while B still accepts the same probe.
Each process runs once with absent serials and once with a shared serial.

The C fixture replaces USB enumeration and open at the ABI boundary. Channel I/O
and lifecycle use the actual native library. Python runs sync and async clients,
JVM runs Java and Kotlin, and C++ runs the RAII and exception-disabled clients.
Set `DART`, `ZIG`, or `DOTNET` to select an installed toolchain.
The Rust facade runs the equivalent scenario directly against its mock USB bus:

```sh
cd rust
cargo test -p allblue --no-default-features --features usb,async --lib public_usb_selector_survives_open_and_detach
```

These tests verify SDK forwarding on the hosted fixture. Windows driver and
physical-interface verification requires a Windows machine with two devices.
Web uses WebUSB in `ts/packages/web/src/usb_web.ts`. MiniApp rejects USB open in
`ts/packages/miniapp/test/runtime.test.mjs`. Swift has no shipped Windows USB
asset. See issue #210 for the physical probe and retained-endpoint sequence.

The C, C++, Go, Dart, JVM and Zig lanes also consume three Android USB hotplug
records through their public bindings. The fixture supplies the same attachment
ID, device name and interface descriptors across attach, permission grant and
detach. Serial appears after grant. Android host state transitions are exercised
by `UsbAttachmentTest` under `platforms/android`.

Run `tests/usb-identity/run.sh c access` for the common C Access operations.
The hosted grant fixture starts with two ungranted attachments. It exercises
silent status, denied and timed-out requests, explicit preparation followed by
noninteractive open, interactive open, the target-specific data receipt and
stale-target failure. The separate native C probe links the unmodified shared
library and uses a harmless Linux file descriptor to verify owned prepared
results and descriptor cleanup on cancellation and invalid-device open.

Run `tests/usb-identity/run.sh dart access` to check the Dart VM facade
against the same hosted grant fixture. It checks passive status, explicit
preparation, a noninteractive open of the returned attachment, typed denial
and timeout, and stale-target rejection after attachment A is removed. It also
runs the unmodified Linux shared library to verify that preparation and failed
open preserve the caller's borrowed descriptor.

Run `tests/usb-identity/run.sh cpp access` for C++17 with exceptions enabled
and disabled. The fixture checks the same exact attachment grants, denials,
timeouts, and stale identity. Against the unmodified Linux shared library,
the returned endpoint keeps its duplicated descriptor alive after the caller
closes the original and releases it after a failed open and endpoint teardown.

Run `tests/usb-identity/run.sh jvm access` or `tests/usb-identity/run.sh node access`
to check the same hosted grant through Java, Kotlin coroutines, or Node.
The JVM lane also checks that a prepared result leaves the borrowed descriptor
usable and keeps the caller's descriptor number after release.

Run `tests/usb-identity/run.sh go access` and `tests/usb-identity/run.sh zig access`
to check option-bearing open on the same pair of attachments. Each client
checks passive refusal, interactive success and distinct receipt bytes, denied
and timed-out grants, and failure when reopening detached A. The final process
in each lane loads the unmodified Linux shared library, passes a live
`/dev/null` descriptor to both passive and interactive USB open, and checks
that each failure leaves the caller's descriptor usable.

The Rust sync/async test above also exercises actual Access dispatch over the
mock USB bus, checking that prepared and interactive opens preserve the
chosen interface and reject a retained target after unplug.
