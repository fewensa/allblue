import 'dart:typed_data';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  test('flow frames arriving during open credit the bound channel', () async {
    final packets = <Uint8List>[];
    final channel = await ALLBlue.open(BleEndpoint(
        deviceId: 'flow',
        writeMode: WriteMode.customFlow,
        customFlow: CustomFlowConfig(parsePacket: (frame) {
          packets.add(frame);
          return FlowDecision(creditDelta: frame.last);
        })));
    addTearDown(channel.close);
    await channel
        .write(Uint8List.fromList([7]), mode: WriteMode.customFlow)
        .timeout(const Duration(seconds: 3));
    expect(packets.single, [42, 1]);
  });

  test('native adapter watcher maps every state and cancels while waiting',
      () async {
    expect(await ALLBlueBle.adapterState(), BleAdapterState.off);
    final states = <BleAdapterState>[];
    final sub = ALLBlueBle.watchAdapterState().listen(states.add);
    await Future.doWhile(() async {
      await Future<void>.delayed(const Duration(milliseconds: 5));
      return states.length < 5;
    }).timeout(const Duration(seconds: 5));
    await sub.cancel().timeout(const Duration(seconds: 1));
    expect(states, [
      BleAdapterState.off,
      BleAdapterState.on,
      BleAdapterState.unauthorized,
      BleAdapterState.unsupported,
      BleAdapterState.unknown
    ]);
  });
  test('typed BLE capability uses the configured ABI and preserves units',
      () async {
    final defaults =
        await ALLBlue.open(const BleEndpoint(deviceId: 'defaults'));
    expect(defaults, isA<BleChannel>());
    await defaults.close();
    final channel = await ALLBlue.open(const BleEndpoint(
        deviceId: 'configured',
        preferredMtu: 247,
        writeStallTimeout: Duration(seconds: 3),
        ivtFallbackOnCreditTimeout: true,
        profileCandidates: [
          BleProfileCandidate(
              service: BleUuidMatch.exact('ff00'),
              write: BleUuidMatch.exact('ff02')),
          BleProfileCandidate(
              service: BleUuidMatch.prefix('0000fff0-'),
              write: BleUuidMatch.pattern('0000fff1-*'),
              notify: BleUuidMatch.exact('fff2'))
        ],
        interChunkDelay: Duration(milliseconds: 8)));
    addTearDown(channel.close);
    final ble = channel as BleChannel;
    final value = await ble.readCharacteristic('180f', serviceUuid: 'fff0');
    expect(value, List.generate(512, (i) => i % 256));
    await expectLater(ble.readCharacteristic('180f'),
        throwsA(isA<ALLBlueInvalidArgException>()));
    await expectLater(ble.readCharacteristic('180f', serviceUuid: 'dead'),
        throwsA(isA<ALLBlueNotFoundException>()));
    await expectLater(
        ble.readCharacteristic('180f',
            serviceUuid: 'fff0', timeout: Duration.zero),
        throwsA(isA<ALLBlueTimeoutException>()));
    final current = await ble.mtu();
    expect([
      current.attMtu,
      current.maxWritePayload,
      current.peerLimit,
      current.effectivePayload
    ], [
      247,
      244,
      20,
      20
    ]);
    final updates = await ble
        .watchMtu()
        .take(2)
        .toList()
        .timeout(const Duration(seconds: 2));
    expect(updates.map((m) => m.effectivePayload), [100, 20]);
    expect(updates.first.attMtu, isNull);
    final profile = await channel.profileInfo();
    expect(profile.writeUuid, '0000fff1-0000-1000-8000-00805f9b34fb');
    expect(profile.flowUuid, isNull);
    expect(profile.writeWithResponse, true);
    final other = await CustomLoopbackChannel.open();
    addTearDown(other.close);
    expect(other, isNot(isA<BleChannel>()));
    for (final ep in [
      const BleEndpoint(deviceId: 'invalid', preferredMtu: 22),
      const BleEndpoint(deviceId: 'invalid', writeStallTimeout: Duration.zero),
      const BleEndpoint(
          deviceId: 'invalid', interChunkDelay: Duration(milliseconds: -1)),
    ]) {
      await expectLater(ALLBlue.open(ep), throwsArgumentError);
    }
  });
}
