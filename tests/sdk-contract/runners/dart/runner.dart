import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_hid/allblue_hid.dart';
import 'package:async/async.dart' show StreamQueue;

abstract interface class Peer {
  FutureOr<ALLBlueChannel> open(int capacity, int mode, int mtu, bool fallback);
  FutureOr<ALLBlueHidDevice> openHid(int features);
  FutureOr<void> control(String op, List<String> args);
  Future<void> waitForWifiJoin();
  void join();
  void free();
}

Uint8List bytes(String hex) => hex == '-'
    ? Uint8List(0)
    : Uint8List.fromList([
        for (int i = 0; i < hex.length; i += 2)
          int.parse(hex.substring(i, i + 2), radix: 16),
      ]);
void equal(Object? got, Object? want) {
  if (got != want) throw StateError('Expected $want, got $got');
}

void compare(Uint8List got, String hex) =>
    equal(got.join(','), bytes(hex).join(','));

Future<void> status(
  Future<void> Function() action,
  int expected, [
  String? variant,
  bool wifiJoin = false,
]) async {
  int code = 0;
  try {
    await action();
  } on ALLBlueException catch (error) {
    equal(error.message.isNotEmpty, true);
    code = error.code.code;
    if (variant != null) {
      equal(error.code.name.toLowerCase(), variant.toLowerCase());
      equal(
        error.runtimeType,
        ALLBlueException.fromStatus(expected).runtimeType,
      );
    }
  } on ALLBlueHidException catch (error) {
    equal(error.message.isNotEmpty, true);
    code = error.code.code;
  }
  if (wifiJoin && code == -11) return;
  equal(code, expected);
}

class Watch<T> {
  Watch(Stream<T> source) : queue = StreamQueue(source) {
    pending = queue.next;
  }
  final StreamQueue<T> queue;
  late Future<T> pending;
  bool consumed = false;
  Future<T> next() {
    if (consumed) pending = queue.next;
    consumed = true;
    return pending.timeout(const Duration(seconds: 1));
  }

  Future<void> close() async {
    // Cancellation may finish a pending read with "No element".
    pending.ignore();
    await queue.cancel(immediate: true);
  }
}

class Fixture {
  Fixture(this.peer);
  final Peer peer;
  ALLBlueChannel? channel;
  ALLBlueHidDevice? device;
  final watchers = <String, Watch<Uint8List>>{};
  Watch<ConnectionState>? states;
  int port = 0;
  bool tcp = false;
  Watch<ALLBluePacket>? packets;
  Watch<ALLBlueDevice>? devices;
  Watch<HidInputReport>? reports;
  Future<void>? closing;
  int elapsed = 0;
  ALLBlueChannel get ch => channel!;
  ALLBlueHidDevice get hid => device!;

  Future<void> execute(String op, List<String> a) async {
    int n(int i) => int.parse(a[i]);
    Duration ms(int i) => Duration(milliseconds: n(i));
    final timer = Stopwatch()..start();
    switch (op) {
      case 'OPEN_CHANNEL':
      case 'OPEN_CHANNEL_WITHOUT_FF03':
        channel = await peer.open(n(0), n(1), n(2), op.endsWith('FF03'));
      case 'OPEN_RADIO':
        break;
      case 'ASSERT_SCAN_UNSUPPORTED':
        await status(() async { await WifiHotspot.scan(); }, -7);
      case 'ASSERT_WIFI_AP':
        final ap = (await WifiHotspot.scan(timeout: const Duration(seconds: 3)))[n(0)];
        equal(ap.ssid, 'Office-${a[0]}');
        equal(ap.security.index, n(2));
        equal(ap.bssid, '02:00:00:00:00:0${a[0]}');
        equal(ap.frequencyMhz, n(1));
        equal(ap.band, [WifiBand.band2Ghz, WifiBand.band5Ghz, WifiBand.band6Ghz, WifiBand.band5Ghz][n(0)]);
        equal(ap.rssiDbm, n(0) == 3 ? -60 : null);
        equal(ap.seenTimestampMs, null);
      case 'ASSERT_WIFI_CURRENT':
        final info = (await WifiHotspot.currentNetwork())!;
        equal(info.ssid, 'Office-2');
        equal(info.bssid, '02:00:00:00:00:02');
        equal(info.frequencyMhz, 5955);
        equal(info.band, WifiBand.band6Ghz);
        equal(info.rssiDbm, null);
        equal(info.seenTimestampMs, null);
      case 'ASSERT_WIFI_CANCEL':
        final pending = WifiHotspot.connect(const WifiHotspotConfig(ssid: SsidMatch.exact('Office-0')));
        final checked = status(() async { await pending; }, n(0), null, true);
        await peer.waitForWifiJoin();
        WifiHotspot.cancelConnect();
        await checked;
      case 'OPEN_TCP':
        tcp = true;
        channel = await ALLBlue.open(TcpEndpoint(host: '127.0.0.1', port: n(0),
            bind: const NetworkBinding(localIp: '127.0.0.1')));
      case 'OPEN_UDP':
        port = n(0);
        channel = await ALLBlue.open(UdpEndpoint(remoteHost: '127.0.0.1', remotePort: port));
        packets = Watch(ch.watchPackets());
      case 'OPEN_PROBE':
      case 'OPEN_MDNS':
        const host = '127.0.0.1';
        port = n(0);
        final options = NetDiscoveryOptions(
          bind: const NetworkBinding(localIp: host),
          udpProbes: op == 'OPEN_PROBE' ? [
            for (final query in [7, 8]) UdpProbeSpec(port: port, localPort: n(1),
                target: const UdpProbeTarget.unicast(host), payload: Uint8List.fromList([query]),
                interval: const Duration(seconds: 5)),
          ] : [],
          mdnsServiceTypes: op == 'OPEN_MDNS' ? ['_pdl-datastream._tcp'] : [],
          mdnsDestination: op == 'OPEN_MDNS' ? '$host:$port' : null,
        );
        devices = Watch(ALLBlue.discover(transport: Transport.net, net: options));
      case 'ASSERT_DATAGRAM':
        final item = await packets!.next();
        equal(item.remoteIp, '127.0.0.1');
        equal(item.remotePort, port);
        compare(item.data, a[0]);
      case 'ASSERT_PROBE_RESPONSE':
      case 'ASSERT_DNS_SD':
        final device = await devices!.next();
        final detail = device.detail as NetDetail;
        equal(detail.host, '127.0.0.1');
        equal(detail.port, port);
        if (op == 'ASSERT_PROBE_RESPONSE') {
          compare(detail.rawProbeResponse, a[0]);
        } else {
          final name = String.fromCharCodes(bytes(a[0]));
          equal(device.name, name);
          equal(detail.serviceInstanceName, name);
          equal(detail.hostname, a[1]);
          equal(detail.serviceType, a[2]);
          final txt = {for (final (k, v) in detail.txtRecords) k: String.fromCharCodes(v)};
          equal(txt['id'], '176');
          equal(txt['mode'], 'raw');
        }
      case 'DELAY_READ':
        await Future<void>.delayed(ms(0));
      case 'OPEN_HID':
        device = await peer.openHid(n(0));
      case 'WATCH_OPEN':
        watchers[a[0]] = Watch(ch.watch());
      case 'WATCH_CLOSE':
        await watchers.remove(a[0])!.close();
      case 'ASSERT_WATCH_NEXT':
        compare(await watchers[a[0]]!.next(), a[1]);
      case 'WATCH_STATE_OPEN':
        states = Watch(ch.watchState());
      case 'ASSERT_DISCONNECTED_EVENT':
        while (await states!.next() != ConnectionState.disconnected) {}
      case 'CLEAR_READ_BUFFER':
        await ch.clearReadBuffer();
      case 'ASSERT_TRY_READ':
        compare(await ch.tryRead(maxBytes: n(0)), a[1]);
      case 'ASSERT_READ':
        compare(await ch.read(maxBytes: n(0), timeout: ms(1)), a[2]);
      case 'ASSERT_READ_EXACT':
        compare(await ch.readExact(n(0), timeout: ms(1)), a[2]);
      case 'ASSERT_READ_STATUS':
        if (tcp && n(2) == -5) {
          compare(await ch.read(maxBytes: n(0), timeout: ms(1)), '-');
          equal(ch.state, ConnectionState.disconnected);
        } else {
          await status(() => ch.read(maxBytes: n(0), timeout: ms(1)), n(2));
        }
      case 'ASSERT_EXACT_STATUS':
        await status(() => ch.readExact(n(0), timeout: ms(1)), n(2));
      case 'ASSERT_WRITE':
      case 'ASSERT_WRITE_ERROR':
        await status(
          () => ch.write(bytes(a[0])),
          int.parse(a.last),
          op.endsWith('ERROR') ? a[1] : null,
        );
      case 'SET_CUSTOM_FLOW':
        await ch.setCustomFlow(
          CustomFlowConfig(
            initialCredits: n(0),
            initialMtu: n(1),
            parsePacket: (p) => FlowDecision(
              creditDelta: p.isEmpty ? 0 : p[0],
              newMtu: p.length < 3 ? null : p[1] | (p[2] << 8),
            ),
          ),
        );
      case 'UNSET_CUSTOM_FLOW':
        await ch.setCustomFlow(null);
      case 'ASSERT_CLOSE':
        await ch.close();
      case 'SCHEDULE_CLOSE':
        closing = Future<void>.delayed(ms(0), ch.close);
      case 'ASSERT_WIFI_BAND':
        const bands = {
          'unknown': WifiBand.unknown,
          '2.4ghz': WifiBand.band2Ghz,
          '5ghz': WifiBand.band5Ghz,
          '6ghz': WifiBand.band6Ghz,
        };
        equal(
          WifiAccessPoint('ap', WifiSecurity.open, frequencyMhz: n(0)).band,
          bands[a[1]],
        );
      case 'ASSERT_NET_TRANSPORT':
        if (Transport.net.code != n(0)) throw StateError('Net transport code');
      case 'ASSERT_ELAPSED':
        if (elapsed < n(0) || elapsed >= n(1))
          throw StateError('Elapsed ${elapsed}ms');
      case 'HID_OUTPUT':
        await hid.writeOutputReport(n(0), bytes(a[1]));
      case 'ASSERT_INPUT':
        final (id, data) = await hid.readInputReport(maxBytes: n(0));
        equal(id, n(1));
        compare(data, a[2]);
      case 'ASSERT_INPUT_STATUS':
        await status(
          () => hid.readInputReport(maxBytes: n(0), timeout: ms(1)),
          n(2),
        );
      case 'HID_SEND_FEATURE':
        await hid.sendFeatureReport(n(0), bytes(a[1]));
      case 'ASSERT_FEATURE':
        compare(await hid.getFeatureReport(n(0)), a[1]);
      case 'ASSERT_FEATURE_STATUS':
        await status(() => hid.getFeatureReport(n(0)), n(1));
      case 'HID_WATCH':
        reports = Watch(hid.watchInputReports());
      case 'ASSERT_HID_WATCH':
        final report = await reports!.next();
        equal(report.reportId, n(0));
        compare(report.data, a[1]);
      case 'HID_CLEAR':
        await hid.clearReadBuffer();
      case 'HID_CLOSE':
        await hid.close();
      default:
        await peer.control(op, a);
    }
    elapsed = timer.elapsedMilliseconds;
  }

  Future<void> finish() async {
    await closing;
    peer.join();
    for (final w in watchers.values) {
      await w.close();
    }
    await devices?.close();
    await packets?.close();
    await states?.close();
    await reports?.close();
    await channel?.close();
    await device?.close();
    peer.free();
  }
}

Future<void> run(
  String mode,
  String transcript,
  Peer Function() newPeer,
) async {
  Fixture? fixture;
  String name = '';
  int count = 0;
  for (final line in transcript.trim().split('\n')) {
    final fields = line.split(' ');
    final op = fields.first;
    if (op == 'CASE') {
      equal(fixture, null);
      fixture = Fixture(newPeer());
      name = fields[1];
      count = 0;
    } else if (op == 'END_CASE') {
      await fixture!.finish();
      fixture = null;
      print('CONTRACT_PASS $mode $name $count');
    } else {
      try {
        await fixture!
            .execute(op, fields.sublist(1))
            .timeout(const Duration(seconds: 5));
      } catch (error, stack) {
        Error.throwWithStackTrace(StateError('$name: $line: $error'), stack);
      }
      if (op.startsWith('ASSERT_')) count++;
    }
  }
  equal(fixture, null);
}
