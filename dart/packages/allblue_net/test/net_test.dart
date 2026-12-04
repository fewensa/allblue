@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart' show ALLBlue, ALLBlueInvalidArgException;
import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

const host = '127.0.0.1';
const timeout = Duration(seconds: 5);

Future<ServerSocket> tcpPeer() async {
  final server = await ServerSocket.bind(host, 0);
  server.listen((socket) {
    socket.listen(socket.add, onDone: socket.destroy);
  });
  addTearDown(server.close);
  return server;
}

Future<RawDatagramSocket> udpPeer(
    void Function(RawDatagramSocket, Datagram) reply) async {
  final server = await RawDatagramSocket.bind(host, 0);
  server.listen((event) {
    if (event != RawSocketEvent.read) return;
    final packet = server.receive();
    if (packet != null) reply(server, packet);
  });
  addTearDown(server.close);
  return server;
}

void main() {
  test('shared hotspot TCP and UDP', () async {
    const wifi = WifiHotspotConfig(ssid: SsidMatch.exact('Printer'));
    final tcp = await ALLBlue.open(TcpEndpoint(host: host,
        port: int.parse(Platform.environment['ALLBLUE_HOTSPOT_TCP_PORT']!), wifi: wifi), interactive: true);
    addTearDown(tcp.close);
    final udp = await ALLBlue.open(UdpEndpoint(remoteHost: host,
        remotePort: int.parse(Platform.environment['ALLBLUE_HOTSPOT_UDP_PORT']!), wifi: wifi));
    addTearDown(udp.close);
    await tcp.write(Uint8List.fromList([84]));
    await tcp.close();
    await udp.write(Uint8List.fromList([85]));
    await udp.close();
  }, skip: !Platform.environment.containsKey('ALLBLUE_HOTSPOT_TCP_PORT'));

  test('TCP and UDP reject competing hotspot and explicit routes', () async {
    const wifi = WifiHotspotConfig(ssid: SsidMatch.exact('Printer'));
    const bind = NetworkBinding(localIp: host);
    for (final endpoint in const <NetEndpoint>[
      TcpEndpoint(host: host, port: 9100, bind: bind, wifi: wifi),
      UdpEndpoint(remoteHost: host, remotePort: 9101, bind: bind, wifi: wifi),
    ]) {
      await expectLater(ALLBlue.open(endpoint), throwsA(isA<ALLBlueInvalidArgException>()));
    }
  });

  test('TCP streams binary data through the native channel', () async {
    final peer = await tcpPeer();
    final channel =
        await ALLBlueNet.open(TcpEndpoint(host: host, port: peer.port));
    addTearDown(channel.close);
    expect(channel.netInfo?.localIp, host);
    expect(channel.netInfo?.localPort, greaterThan(0));
    expect(channel.netInfo?.remoteIp, host);
    expect(channel.netInfo?.remotePort, peer.port);
    final data = Uint8List.fromList([0, 3, 255]);
    await channel.write(data);
    expect(await channel.readExact(data.length, timeout: timeout), data);
  });

  test('watch-only native TCP drains beyond the pull-buffer capacity',
      () async {
    final server = await ServerSocket.bind(host, 0);
    addTearDown(server.close);
    final incoming = server.first;
    final channel = await ALLBlueNet.open(TcpEndpoint(
      host: host,
      port: server.port,
      readBufferCapacity: 1024,
      overflowPolicy: OverflowPolicy.block,
    ));
    addTearDown(channel.close);
    final peer = await incoming.timeout(timeout);
    addTearDown(peer.destroy);
    final expected = Uint8List.fromList(List.generate(8192, (i) => i & 255));
    final collected = channel
        .watch(queueCapacity: 65536)
        .expand((chunk) => chunk)
        .take(expected.length)
        .toList()
        .timeout(timeout);
    peer.add(expected);
    await peer.flush().timeout(timeout);
    expect(await collected, orderedEquals(expected));
  });

  test('UDP preserves native packet boundaries', () async {
    final peer = await udpPeer((s, d) => s.send(d.data, d.address, d.port));
    final channel = await ALLBlueNet.open(
        UdpEndpoint(remoteHost: host, remotePort: peer.port));
    addTearDown(channel.close);
    final packets = channel
        .watchPackets()
        .take(2)
        .map((p) {
          expect(p.kind, PacketKind.data);
          expect((p.remoteIp, p.remotePort, p.source),
              (host, peer.port, '$host:${peer.port}'));
          return p.data;
        })
        .toList()
        .timeout(timeout);
    final first = Uint8List.fromList([0, 255]);
    final second = Uint8List.fromList([5]);
    var submitted = false;
    final report =
        await channel.writeReport(first, onSubmitted: () => submitted = true);
    expect(submitted, isTrue);
    expect([report.outcome, report.confirmation, report.confirmedBytes],
        [WriteOutcome.success, WriteConfirmation.osAccepted, first.length]);
    await channel.write(second);
    expect(await packets, [first, second]);
  });

  for (final protocol in NetProtocol.values) {
    test('${protocol.name} discovery round-trips the endpoint', () async {
      final payload = Uint8List.fromList([0, 1, 200]);
      final response = Uint8List.fromList([200, 1, 0]);
      final port = protocol == NetProtocol.tcp
          ? (await tcpPeer()).port
          : (await udpPeer((s, d) {
              expect(d.data, payload);
              s.send(response, d.address, d.port);
            }))
              .port;
      final options = NetDiscoveryOptions(
          bind: const NetworkBinding(localIp: host),
          tcpCandidates: protocol == NetProtocol.tcp ? [(host, port)] : [],
          udpProbes: protocol == NetProtocol.udp
              ? [
                  UdpProbeSpec(
                      target: const UdpProbeTarget.unicast(host),
                      port: port,
                      payload: payload)
                ]
              : []);
      final device = await ALLBlueNet.discover(options).timeout(timeout).first;
      final detail = device.detail as NetDetail;
      expect(detail.protocol, protocol);
      expect(detail.host, host);
      expect(detail.port, port);
      expect(detail.bind?.interfaceIndex, isPositive);
      if (protocol == NetProtocol.udp) {
        expect(detail.rawProbeResponse, response);
      }
      final endpoint = device.toEndpoint() as NetEndpoint;
      expect(endpoint.bind, same(detail.bind));
      if (endpoint is TcpEndpoint) {
        expect((endpoint.host, endpoint.port), (host, port));
      } else {
        final udp = endpoint as UdpEndpoint;
        expect((udp.remoteHost, udp.remotePort), (host, port));
      }
    });
  }
}
