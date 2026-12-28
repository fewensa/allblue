## 0.4.5

- Use the updated core to retire native watchers when a Dart isolate exits.

## 0.4.4

- Release temporary iOS hotspot configurations on the last close, including already associated networks, and improve cleanup after cancelled joins.

## 0.4.3

- Isolate non-fatal UDP probe send errors, deduplicate shared probe targets, and stagger initial bursts in native network discovery.

## 0.4.2

- Forward interaction and filtering options during discovery, and interaction, retry, and cancellation options when opening a channel.

## 0.4.1

- Synchronize package version for the ALLBlue v0.4.1 release.

## 0.4.0

- Update to the ALLBlue v0.4.0 release.

## 0.3.1

- Synchronize package version for the ALLBlue v0.3.1 release.

## 0.3.0

- Add HarmonyOS NEXT (OHOS) TCP/UDP, UDP/mDNS discovery, per-socket binding via `OH_NetConn_BindSocket`, and process-wide network binding via `connection.setAppNet` through the host.

## 0.2.11

- Clean NUL-padded network discovery labels while preserving exact host and interface selectors.

## 0.2.10

- Synchronize package version for the ALLBlue v0.2.10 release.

## 0.2.9

- Synchronize package version for the ALLBlue v0.2.9 release.

## 0.2.8

- Observe a device hotspot association before opening a TCP or UDP channel.

## 0.2.7

- Synchronize package versions for the ALLBlue 0.2.7 release.

## 0.2.6

- Keep watch-only Dart TCP channels draining with a bounded read-buffer tail, and expose connected TCP address snapshots.

## 0.2.5

- Synchronize package versions for ALLBlue 0.2.5.

## 0.2.4

- Release completed Dart TCP write callbacks when `Socket.flush()` settles.
  Close, peer EOF, or reset still interrupts the active write, and a late
  flush result cannot complete a later write. (#191)
- The opt-in Socket API keeps the same socket, sole inbound reader, and
  write ordering. The default `ALLBlueNet.open(TcpEndpoint(...))` path
  continues to use the native transport.

## 0.2.3

- Add the opt-in `DartTcpChannel` API via `allblue_net_io.dart` on Dart VM
  and Flutter native targets. Connect or adopt an unlistened `dart:io Socket`
  and access that same socket through `channel.socket`.
- The channel owns the socket's sole inbound subscription. Drain sustained
  traffic with `read` or `readExact`. The `watch` stream supplies copies
  and leaves the bounded read track undrained.
- `ALLBlueNet.open(TcpEndpoint(...))` continues to use the native transport.

## 0.2.2

- Synchronize package versions for ALLBlue 0.2.2.

## 0.2.1

- Report unsupported Wi-Fi scan results as `WifiSecurity.unsupported` and reject joins using that security mode. Cancelled joins return `-11`.

## 0.2.0

- Update the network transport to use `allblue_core` 0.2.0.

## 0.1.1

- Add raw TCP and UDP channels, parameterized network discovery, and hotspot association.
