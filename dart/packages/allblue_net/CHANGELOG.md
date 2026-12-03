## Unreleased

- Release completed Dart TCP write callbacks immediately after flush settles, while still interrupting an active write on close, EOF or reset.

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
