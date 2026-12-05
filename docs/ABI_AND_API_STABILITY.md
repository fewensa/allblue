# ABI and API stability

`ALLBLUE_ABI_VERSION` is the C calling-contract generation. The core library reports it
through `allblue_abi_version()`. ABI 1 applies to the 0.2.0 and 0.2.1 headers. Package versions
advance independently of this integer. A compatible addition keeps the ABI version.
An incompatible calling convention, layout, ownership or lifetime change requires a
new ABI generation and a migration path.

## Frozen numbers

| Type | Names in numeric order |
| --- | --- |
| `allblue_status_t` | 0 OK, −1 InvalidArg, −2 NotFound, −3 Permission, −4 Timeout, −5 Disconnected, −6 PacketTooBig, −7 Unsupported, −8 Busy, −9 Io, −10 Internal, −11 Cancelled |
| `allblue_transport_t` | 0 All, 1 BLE, 2 Classic, 3 USB, 4 Serial, 5 Net |
| `allblue_conn_state_t` | 0 Connecting, 1 Connected, 2 Disconnecting, 3 Disconnected |
| `allblue_wifi_security_t` | 0 Open, 1 WPA2 Personal, 2 WPA3 Personal, 3 Unsupported |

Preserve these assignments across native libraries and SDKs. Append new values without
reusing retired numbers. Bindings should preserve unknown numeric values when possible.
Caller cancellation, elapsed deadlines and peer disconnects have distinct statuses.
Unsupported Wi-Fi security is valid in scan results and cannot be selected for a join.

## Extending ABI 1

* Preserve exported names, signatures, calling conventions and callback ownership.
  Add a function for new behavior that needs a different signature.
* Callers zero-initialize versioned input structs and supply `struct_size = sizeof(options)`.
  Callees may read only fields covered by the caller’s size. Append optional fields with
  zero defaults. Preserve existing offsets and alignment.
* A struct passed by value or used as an array element has a fixed stride. Use a new type
  and entry point for incompatible extensions. Return additional metadata through accessors
  when a borrowed output struct has no size field.
* Keep handles opaque. A new release must continue to accept existing release functions,
  allocator pairing, null handling, callback threading and external unregister/drain rules.
* Compile the public headers as C11 and C++17. The hygiene gate links references to the
  frozen native symbols and checks enum values using compile-time assertions. The manifest
  in `c/abi-baseline.json` grows when a public symbol or integer is introduced.

## Watcher delivery

Rust byte and packet watchers have independent bounded queues. Capacity counts chunks or
packets, and zero selects 256. Broadcast delivery evicts the oldest queued event on
overflow. Inspect `dropped()` for a subscription’s cumulative loss. Select
`WatcherOptions::reliable(capacity)` for a lossless subscription. Each frame reaches the
broadcast queues before the transport waits for space in reliable queues in registration
order. The slowest reliable consumer limits the rate of subsequent frames. State delivery
and closing subscriptions do not require space in data queues. Closing wakes waiting
producers and consumers. On native targets each data callback and queue doorbell runs on an
independent worker with a bounded mailbox. External channel close drains queued callbacks.
Custom C driver injections complete their callback batch before returning. A reentrant
injection from a callback can enqueue work without waiting on the same worker.
Explicit unwatch cancels pending calls and drains a callback already running. A callback
may unwatch or close reentrantly. Keep its context live until active calls return.

The primary TCP and Classic pull reader retains its bounded,
lossless backpressure.

## Write completion and cancellation

A write report records success, failure or cancellation, plus the confirmation level the
driver can observe. The confirmed byte count is a prefix. A driver may also report how
many bytes it submitted with uncertain delivery. If that count is unavailable, preserve
the unknown value. The unsubmitted count identifies the suffix known to be unsent.
Check the confirmation level before deciding whether to retry a partial write.

The native TCP and UDP drivers report OS acceptance. Peer acknowledgement requires a
driver that can observe it. Applications that need proof a device processed a command
must use the device protocol. Where submission is observable, the submission callback
can signal that milestone before the final report.

`cancelWrites()` applies to writes already active or queued on the channel at its cutoff.
Later writes can proceed on the same connection. Cancellation keeps its public status
`-11` alongside the partial byte counts. A timeout uses `-4` and a disconnect uses `-5`.

## SDK evolution and 1.0

Deprecate APIs first, using Rust `#[deprecated]`, a C/C++ `ALLBLUE_DEPRECATED` annotation
or the SDK language’s `@Deprecated` or `@deprecated` equivalent. Document the replacement
and migration in the release notes. Before 1.0 allow at least one full minor release
cycle for migration. Keep deprecated entry points throughout 1.x.

Graduation to 1.0 requires reviewed stable ownership, error, threading, layout and
version-negotiation contracts, passing ABI and cross-SDK contract gates on supported
targets, and documented migration paths for outstanding deprecations. Remove or
incompatibly change stable APIs only at a major boundary.
