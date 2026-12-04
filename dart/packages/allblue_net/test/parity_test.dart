@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

const host = '127.0.0.1';
const timeout = Duration(seconds: 6);

void main() {
  test('a cancelled join reports the cancellation status', () async {
    final token = WifiConnectToken()..cancel();
    await expectLater(
        WifiHotspot.connect(
            const WifiHotspotConfig(ssid: SsidMatch.exact('test')),
            cancelToken: token),
        throwsA(isA<ALLBlueCancelledException>()
            .having((e) => e.code, 'code', ALLBlueErrorCode.cancelled)));
  });

  for (final halfClose in [false, true]) {
    test('delayed TCP read preserves 1 MiB, half-close $halfClose', () async {
      final server = await ServerSocket.bind(host, 0);
      addTearDown(server.close);
      final accepted = Completer<Socket>();
      server.listen(accepted.complete);
      final channel =
          await ALLBlueNet.open(TcpEndpoint(host: host, port: server.port));
      addTearDown(channel.close);
      final peer = await accepted.future;
      addTearDown(peer.destroy);
      final bytes = Uint8List.fromList(
          List.generate(1048576, (i) => (i ^ (i >> 8) ^ (i >> 16)) & 255));
      peer.add(bytes);
      await peer.flush();
      if (halfClose) await peer.close();
      await Future<void>.delayed(const Duration(milliseconds: 500));
      final received = await channel.readExact(bytes.length, timeout: timeout);
      expect(received, orderedEquals(bytes));
    });
  }

  for (final reset in [false, true]) {
    test('packet and byte watchers distinguish TCP reset=$reset from EOF',
        () async {
      final server = await RawServerSocket.bind(host, 0);
      addTearDown(server.close);
      final accepted = Completer<RawSocket>();
      server.listen(accepted.complete);
      final channel =
          await ALLBlueNet.open(TcpEndpoint(host: host, port: server.port));
      addTearDown(channel.close);
      expect(channel.disconnectReason, isNull);
      final cause = channel
          .watchState()
          .where((s) => s == ConnectionState.disconnected)
          .map((_) => channel.disconnectReason!)
          .first;
      final packetErrors = <Object>[], byteErrors = <Object>[];
      final packetDone = Completer<void>(), byteDone = Completer<void>();
      channel.watchPackets().listen((_) {},
          onError: packetErrors.add, onDone: packetDone.complete);
      channel
          .watch()
          .listen((_) {}, onError: byteErrors.add, onDone: byteDone.complete);
      final peer = await accepted.future;
      addTearDown(peer.close);
      if (reset) {
        final linger = ByteData(Platform.isWindows ? 4 : 8);
        if (Platform.isWindows) {
          linger.setUint16(0, 1, Endian.host);
        } else {
          linger.setInt32(0, 1, Endian.host);
        }
        final linux = Platform.isLinux || Platform.isAndroid;
        peer.setRawOption(RawSocketOption(linux ? 1 : 0xffff, linux ? 13 : 0x80,
            linger.buffer.asUint8List()));
        await peer.close();
      } else {
        peer.shutdown(SocketDirection.send);
      }
      await Future.wait([packetDone.future, byteDone.future]).timeout(timeout);
      final reason = await cause.timeout(timeout);
      expect(reason.kind,
          reset ? DisconnectKind.transportError : DisconnectKind.peerClosed);
      if (reset) expect(reason.message!.toLowerCase(), contains('reset'));
      for (final errors in [packetErrors, byteErrors]) {
        if (reset) {
          expect(errors.single.toString().toLowerCase(), contains('reset'));
        } else {
          expect(errors, isEmpty);
        }
      }
      if (reset) {
        await expectLater(
            channel.read(),
            throwsA(predicate(
                (e) => e.toString().toLowerCase().contains('reset'))));
      } else {
        expect(await channel.read(), isEmpty);
      }
    });
  }

  test('Wi-Fi observations retain optional measurements and derive band', () {
    const ap = WifiAccessPoint('ap', WifiSecurity.open,
        bssid: '01:23:45:67:89:ab',
        rssiDbm: -52,
        frequencyMhz: 2412,
        seenTimestampMs: 0);
    expect([ap.bssid, ap.rssiDbm, ap.frequencyMhz, ap.seenTimestampMs, ap.band],
        ['01:23:45:67:89:ab', -52, 2412, 0, WifiBand.band2Ghz]);
    for (final (mhz, band) in [
      (null, WifiBand.unknown),
      (5180, WifiBand.band5Ghz),
      (5955, WifiBand.band6Ghz)
    ]) {
      expect(
          WifiHotspotInfo(
                  ssid: 'ap',
                  binding: const NetworkBinding(),
                  prefixLen: 24,
                  frequencyMhz: mhz)
              .band,
          band);
    }
  });

  for (final deduplicate in [true, false]) {
    test(
        'fixed local port delivers distinct UDP responses, deduplicate=$deduplicate',
        () async {
      final peer = await RawDatagramSocket.bind(host, 0);
      addTearDown(peer.close);
      final reservation = await RawDatagramSocket.bind(host, 0);
      final localPort = reservation.port;
      reservation.close();
      peer.listen((event) {
        if (event != RawSocketEvent.read) return;
        final request = peer.receive()!;
        expect(request.port, localPort);
        for (final data in [
          [0],
          [0],
          [1, 2]
        ]) {
          peer.send(data, request.address, request.port);
        }
      });
      final devices = ALLBlueNet.discover(NetDiscoveryOptions(
          bind: const NetworkBinding(localIp: host),
          deduplicateResponses: deduplicate,
          udpProbes: [
            UdpProbeSpec(
                target: const UdpProbeTarget.unicast(host),
                port: peer.port,
                localPort: localPort,
                payload: Uint8List.fromList([7]),
                interval: timeout)
          ]));
      final replies = await devices
          .take(deduplicate ? 2 : 3)
          .map((d) => (d.detail as NetDetail).rawProbeResponse)
          .toList()
          .timeout(timeout);
      expect(replies, [
        [0],
        if (!deduplicate) [0],
        [1, 2]
      ]);
    });
  }

  test('DNS-SD keeps the PTR instance as the display name', () async {
    final peer = await RawDatagramSocket.bind(host, 0);
    addTearDown(peer.close);
    const service = '_pdl-datastream._tcp.local';
    List<int> name(String s) => [
          for (final label in s.split('.')) ...[
            label.length,
            ...ascii.encode(label)
          ],
          0
        ];
    final instance = name('Front Desk.$service'), target = name('device.local');
    List<int> rr(List<int> owner, int type, List<int> data) =>
        [...owner, 0, type, 0, 1, 0, 0, 0, 60, 0, data.length, ...data];
    peer.listen((e) {
      if (e != RawSocketEvent.read) return;
      final query = peer.receive()!;
      final message = [
        0,
        0,
        0x84,
        0,
        0,
        0,
        0,
        4,
        0,
        0,
        0,
        0,
        ...rr(name(service), 12, instance),
        ...rr(instance, 33, [0, 0, 0, 0, 0x23, 0x8c, ...target]),
        ...rr(instance, 16, [3, ...ascii.encode('a=b')]),
        ...rr(target, 1, [127, 0, 0, 1])
      ];
      peer.send(message, query.address, query.port);
    });
    final device = await ALLBlueNet.discover(NetDiscoveryOptions(
            bind: const NetworkBinding(localIp: host),
            mdnsDestination: '$host:${peer.port}',
            mdnsServiceTypes: const ['_pdl-datastream._tcp']))
        .first
        .timeout(timeout);
    expect(device.name, 'Front Desk');
    expect((device.detail as NetDetail).serviceInstanceName, 'Front Desk');
  });
}
