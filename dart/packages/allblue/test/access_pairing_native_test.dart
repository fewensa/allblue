@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

void main() {
  test('Local Network selector has no endpoint on desktop', () async {
    const request = AccessRequest.localNetwork();
    for (final result in [
      await ALLBlue.accessStatus(request),
      await ALLBlue.requestAccess(request),
    ]) {
      expect(result.status, AccessStatus.unsupported);
      expect(result.endpoint, isNull);
    }
  }, skip: Platform.environment['ALLBLUE_PAIRING_FIXTURE'] == '1');

  final fixture = Platform.environment['ALLBLUE_PAIRING_FIXTURE'] == '1';
  const target =
      ClassicEndpoint(deviceId: '00:11:22:33:44:55', rfcommChannel: 3);

  test('Dart pairs the exact target through a scoped asynchronous prompt',
      () async {
    var count = 0;
    final request = AccessRequest.pair(target, handler: (prompt) async {
      count++;
      expect(prompt.deviceId, target.deviceId);
      expect(prompt.kind, PairingChallengeKind.confirm);
      expect(prompt.passkey, 321456);
      return const PairingReply.accept();
    });
    expect((await ALLBlue.accessStatus(request)).status,
        AccessStatus.pairingNeeded);
    expect(count, 0);
    final access = await ALLBlue.requestAccess(request);
    expect(access.status, AccessStatus.ready);
    expect(access.endpoint, same(target));
    expect(count, 1);
    expect(
        (await ALLBlue.requestAccess(AccessRequest.pair(target,
                handler: (_) => const PairingReply.reject())))
            .status,
        AccessStatus.denied);
  }, skip: !fixture);

  test('Dart ignores a late reply after pairing times out', () async {
    final reply = Completer<PairingReply>();
    final request = AccessRequest.pair(
      target,
      timeout: const Duration(milliseconds: 120),
      handler: (_) => reply.future,
    );
    expect((await ALLBlue.requestAccess(request)).status, AccessStatus.timeout);
    reply.complete(const PairingReply.accept());
    expect(
        (await ALLBlue.requestAccess(AccessRequest.pair(target,
                handler: (_) => const PairingReply.cancel())))
            .status,
        AccessStatus.cancelled);
  }, skip: !fixture);
}
