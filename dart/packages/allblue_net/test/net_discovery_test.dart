@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart'
    show ALLBlue, ALLBlueInvalidArgException, Transport;
import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

const host = '127.0.0.1';

Future<RawDatagramSocket> peer(void Function(RawDatagramSocket) ready) async {
  final socket = await RawDatagramSocket.bind(host, 0);
  socket.listen((event) {
    if (event == RawSocketEvent.read) ready(socket);
  });
  addTearDown(socket.close);
  return socket;
}

void main() {
  test('bound UDP discovery stops after the first accepted reply', () async {
    final link = (await ALLBlueNet.interfaces()).firstWhere(
      (entry) => entry.bind.localIp == host,
    );
    expect(link.kind, NetInterfaceKind.loopback);
    expect(link.bind.interfaceIndex, greaterThan(0));
    expect(link.prefixLen, inInclusiveRange(1, 32));

    final sockets = <RawDatagramSocket>[];
    for (final reply in ['wrong', 'valid']) {
      sockets.add(
        await peer((socket) {
          final request = socket.receive()!;
          socket.send(reply.codeUnits, request.address, request.port);
        }),
      );
    }
    var delayed = false;
    sockets.add(
      await peer((socket) {
        socket.receive();
        delayed = true;
      }),
    );

    final replies = <String>[];
    final results = StreamIterator(
      ALLBlue.discover(
        transport: Transport.net,
        interactive: true,
        filter: (device) {
          final detail = device.detail as NetDetail;
          final reply = String.fromCharCodes(detail.rawProbeResponse);
          replies.add(reply);
          return reply == 'valid';
        },
        net: NetDiscoveryOptions(
          bind: link.bind,
          stopUdpOnFirstMatch: true,
          udpProbes: [
            for (var i = 0; i < sockets.length; i++)
              UdpProbeSpec(
                port: sockets[i].port,
                payload: Uint8List.fromList([42]),
                target: const UdpProbeTarget.hostSweep('$host/32', maxHosts: 1),
                startAfter: Duration(milliseconds: [0, 100, 800][i]),
                interval: const Duration(milliseconds: 100),
              ),
          ],
        ),
      ),
    );
    addTearDown(results.cancel);
    expect(
      await results.moveNext().timeout(const Duration(seconds: 3)),
      isTrue,
    );
    expect((results.current.detail as NetDetail).port, sockets[1].port);
    expect(replies, ['wrong', 'valid']);
    expect(
      await results.moveNext().timeout(const Duration(seconds: 3)),
      isFalse,
    );
    await Future<void>.delayed(const Duration(milliseconds: 850));
    expect(delayed, isFalse);
  });

  test(
    'native UDP errors reach the discovery subscriber',
    () async {
      final discovery = ALLBlueNet.discover(
        NetDiscoveryOptions(
          bind: const NetworkBinding(localIp: host),
          udpProbes: [
            UdpProbeSpec(
              target: const UdpProbeTarget.unicast(host),
              port: 0,
              payload: Uint8List.fromList([42]),
            ),
          ],
        ),
      );
      await expectLater(
        discovery,
        emitsInOrder([
          emitsError(isA<ALLBlueInvalidArgException>()),
          emitsDone,
        ]),
      );
    },
    skip: Platform.isLinux ? false : 'Linux rejects UDP sends to port zero',
  );
}
