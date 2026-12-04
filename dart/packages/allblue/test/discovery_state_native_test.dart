@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

void main() {
  test('network watches reflect overlapping public discovery operations',
      () async {
    const host = '127.0.0.1';
    final peer = await RawDatagramSocket.bind(host, 0);
    addTearDown(peer.close);
    final options = NetDiscoveryOptions(
      bind: const NetworkBinding(localIp: host),
      udpProbes: [
        UdpProbeSpec(
            target: const UdpProbeTarget.unicast(host),
            port: peer.port,
            payload: Uint8List.fromList([1]),
            interval: const Duration(seconds: 1)),
      ],
    );
    final states =
        StreamIterator(ALLBlue.watchDiscoveryState(transport: Transport.net));
    addTearDown(states.cancel);
    Future<bool> next() async {
      expect(
          await states.moveNext().timeout(const Duration(seconds: 3)), isTrue);
      return states.current;
    }

    expect(await next(), isFalse);
    final first = ALLBlue.discover(net: options).listen((_) {});
    addTearDown(first.cancel);
    expect(await next(), isTrue);
    final second = ALLBlue.discover(net: options).listen((_) {});
    addTearDown(second.cancel);
    await first.cancel();
    expect(await ALLBlue.isDiscovering(Transport.net), isTrue);
    expect(await ALLBlue.isDiscovering(Transport.all), isTrue);
    await second.cancel();
    expect(await next(), isFalse);
    expect(await ALLBlue.isDiscovering(Transport.net), isFalse);
  });

  test('interactive discovery shares activity until the last lease closes',
      () async {
    const transport = Transport.serial;
    final states =
        StreamIterator(ALLBlue.watchDiscoveryState(transport: transport));
    addTearDown(states.cancel);
    Future<bool> next() async {
      expect(
          await states.moveNext().timeout(const Duration(seconds: 3)), isTrue);
      return states.current;
    }

    expect(await next(), isFalse);
    final first = ALLBlue.discover(transport: transport, interactive: true)
        .listen((_) {});
    addTearDown(first.cancel);
    expect(await next(), isTrue);
    final second = ALLBlue.discover(transport: transport, interactive: true)
        .listen((_) {});
    addTearDown(second.cancel);
    // Let the background registration return before closing the first lease.
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await first.cancel();
    expect(await ALLBlue.isDiscovering(transport), isTrue);
    await second.cancel();
    expect(await next(), isFalse);
  }, skip: !Platform.isLinux);

  test('cancelling interactive startup leaves discovery inactive', () async {
    const transport = Transport.serial;
    final subscription =
        ALLBlue.discover(transport: transport, interactive: true)
            .listen((_) {});
    await subscription.cancel().timeout(const Duration(seconds: 3));
    expect(await ALLBlue.isDiscovering(transport), isFalse);
  }, skip: !Platform.isLinux);
}
