@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

Future<TcpEndpoint> unbound() async {
  final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
  final target = TcpEndpoint(host: '127.0.0.1', port: socket.port);
  await socket.close();
  return target;
}

void main() {
  test('normal open retries connection refusal then exchanges bytes', () async {
    final target = await unbound();
    await expectLater(ALLBlue.open(target), throwsA(isA<ALLBlueException>()));
    final opening = ALLBlue.open(target, retry: const OpenRetry(
        maxAttempts: 30, delay: Duration(milliseconds: 25), timeout: Duration(seconds: 3)));
    await Future<void>.delayed(const Duration(milliseconds: 100));
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, target.port);
    addTearDown(server.close);
    final accept = server.first.timeout(const Duration(seconds: 4));
    final channel = await opening;
    addTearDown(channel.close);
    final peer = await accept;
    addTearDown(peer.destroy);
    await channel.write(Uint8List.fromList([37]));
    expect(await peer.first, [37]);
    peer.add([71]);
    await peer.flush();
    expect(await channel.readExact(1), [71]);
  });

  test('a total timeout bounds the wait between attempts', () async {
    final target = await unbound();
    await expectLater(ALLBlue.open(target, retry: const OpenRetry(
        maxAttempts: 3, delay: Duration(seconds: 3), timeout: Duration(milliseconds: 100))),
        throwsA(isA<ALLBlueTimeoutException>()));
  });

  test('native cancellation wakes a pending wait', () async {
    final token = OpenCancelToken();
    final target = await unbound();
    final result = expectLater(ALLBlue.open(target, cancelToken: token, retry: const OpenRetry(
        maxAttempts: 3, delay: Duration(seconds: 5), timeout: Duration(seconds: 9))),
        throwsA(isA<ALLBlueCancelledException>()));
    await Future<void>.delayed(const Duration(milliseconds: 50));
    token.cancel();
    await result.timeout(const Duration(seconds: 2));
  });
}
