@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  test('cutoff covers admitted, queued and active native writes only',
      () async {
    final ch = await CustomLoopbackChannel.open(initialWriteReady: false);
    addTearDown(ch.close);
    var callbacks = 0;
    final bytes = Uint8List.fromList([1, 2, 3]);
    final first = ch.writeReport(bytes, onSubmitted: () => callbacks++);
    final queued = ch.write(bytes);
    final failed =
        expectLater(queued, throwsA(isA<ALLBlueCancelledException>()));
    await ch.cancelWrites();
    final a = await first.timeout(const Duration(seconds: 2));
    await failed;
    expect([a.outcome, a.confirmedBytes, a.unsubmittedBytes],
        [WriteOutcome.cancelled, 0, 3]);
    final blocked = ch.writeReport(bytes);
    await Future<void>.delayed(const Duration(milliseconds: 25));
    await ch.cancelWrites();
    expect((await blocked.timeout(const Duration(seconds: 2))).outcome,
        WriteOutcome.cancelled);
    ch.setWriteReady(true);
    final fresh = await ch.writeReport(bytes);
    expect([fresh.outcome, fresh.confirmedBytes, fresh.unsubmittedBytes],
        [WriteOutcome.success, 3, 0]);
    expect(callbacks, 0);
    expect(ch.recordedWrites, [bytes]);
  });

  test('TCP OS acceptance invokes submission before final report', () async {
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    final incoming = server.first;
    final ch =
        await ALLBlue.open(TcpEndpoint(host: '127.0.0.1', port: server.port));
    addTearDown(ch.close);
    final peer = await incoming;
    addTearDown(peer.destroy);
    final events = <String>[];
    final bytes = Uint8List.fromList([1, 2, 3]);
    final receipt =
        await ch.writeReport(bytes, onSubmitted: () => events.add('submitted'));
    events.add('final');
    expect(events, ['submitted', 'final']);
    expect([
      receipt.confirmation,
      receipt.confirmedBytes,
      receipt.submittedUnknownBytes,
      receipt.unsubmittedBytes
    ], [
      WriteConfirmation.osAccepted,
      3,
      0,
      0
    ]);
    expect(await peer.first, bytes);
    await ch.close();
    expect((await ch.writeReport(bytes)).outcome, WriteOutcome.failure);
  });
}
