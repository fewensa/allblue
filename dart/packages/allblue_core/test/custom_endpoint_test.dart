import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

class _Driver implements CustomDriver {
  _Driver(this.transport, {this.framing = DriverFraming.stream});
  @override
  final Transport transport;
  @override
  final DriverFraming framing;
  @override
  int maxPacketSize = 3;
  @override
  WriteConfirmation get confirmation => WriteConfirmation.driverAccepted;
  @override
  bool observesSubmission = true;
  CustomDriverSink? sink;
  int attachments = 0, detachments = 0, closes = 0, failAttach = 0;
  bool blockWrite = false;
  final packets = <Uint8List>[];
  @override
  void attach(CustomDriverSink newSink) {
    sink = newSink;
    attachments++;
    if (failAttach-- > 0) {
      throw const TransientOpenFailure(ALLBlueBusyException('busy'));
    }
  }

  @override
  void detach(CustomDriverSink old) {
    if (identical(old, sink)) sink = null;
    detachments++;
  }

  @override
  void close() {
    closes++;
  }

  @override
  Future<int> writePacket(Uint8List bytes, CustomPacketWrite operation) async {
    packets.add(Uint8List.fromList(bytes));
    if (observesSubmission) operation.submitted();
    if (blockWrite) {
      await operation.cancelled;
      return 0;
    }
    sink?.packet(ALLBluePacket(bytes,
        remoteIp: framing == DriverFraming.datagram ? '127.0.0.1' : null,
        source: transport.name));
    return bytes.length;
  }
}

final class _Gatt extends _Driver implements CustomGattDriver {
  _Gatt() : super(Transport.ble);
  final updates = StreamController<BleMtu>.broadcast();
  final read = Completer<Uint8List>();
  Future<void> dispose() => updates.close();
  @override
  Future<Uint8List> readCharacteristic(String uuid,
          {String? serviceUuid, required Duration timeout}) =>
      uuid == 'pending' ? read.future : Future.value(Uint8List.fromList([7]));
  @override
  Future<BleMtu> mtu() async => const BleMtu(attMtu: 23, effectivePayload: 20);
  @override
  Stream<BleMtu> watchMtu() async* {
    yield await mtu();
    yield* updates.stream;
  }

  @override
  Future<BleProfileInfo> profileInfo() async => const BleProfileInfo(
      serviceUuid: 'ff00',
      writeUuid: 'ff02',
      writeWithResponse: true,
      writeMode: WriteMode.ivtFf03);
}

void main() {
  for (final (label, transport, framing) in [
    ('Classic', Transport.classic, DriverFraming.stream),
    ('USB', Transport.usb, DriverFraming.stream),
    ('TCP', Transport.net, DriverFraming.stream),
    ('UDP', Transport.net, DriverFraming.datagram),
    ('serial', Transport.serial, DriverFraming.stream)
  ]) {
    test('managed $label driver uses standard open, framing and ownership',
        () async {
      final driver = _Driver(transport, framing: framing);
      final endpoint = CustomEndpoint(driver: driver);
      final channel = await ALLBlue.open(endpoint);
      expect(channel, isNot(isA<BleChannel>()));
      final sink = driver.sink!;
      await expectLater(
          ALLBlue.open(endpoint), throwsA(isA<ALLBlueBusyException>()));
      final frames = <ALLBluePacket>[];
      final sub = channel.watchPackets().listen(frames.add);
      final firstTap = channel.watch().first;
      final data = Uint8List.fromList([1, 2, 3, 4]);
      final result = await channel.writeReport(data);
      if (framing == DriverFraming.datagram) {
        expect(result.error, isA<ALLBluePacketTooBigException>());
        expect(driver.packets, isEmpty);
        await channel.write(Uint8List.fromList([1, 2, 3]));
        await channel.write(Uint8List.fromList([4]));
      } else {
        expect(result.confirmedBytes, 4);
      }
      expect(await firstTap, [1, 2, 3]);
      expect(await channel.readExact(4), data);
      await Future<void>.delayed(Duration.zero);
      expect(frames.map((p) => p.data), [
        [1, 2, 3],
        [4]
      ]);
      expect(frames.first.source, transport.name);
      if (framing == DriverFraming.datagram) {
        expect(frames.first.remoteIp, '127.0.0.1');
      }
      final reason =
          channel.watchState().map((_) => channel.disconnectReason?.kind).first;
      sink.disconnect(const DisconnectReason(DisconnectKind.peerClosed));
      expect(await reason, DisconnectKind.peerClosed);
      await Future.wait([channel.close(), channel.close()]);
      expect([driver.detachments, driver.closes], [1, 0]);
      await sub.cancel();
      final next = await ALLBlue.open(CustomEndpoint(
          driver: driver, ownership: DriverOwnership.transferred));
      sink.bytes(data);
      sink.disconnect(const DisconnectReason(DisconnectKind.unknown));
      expect(await next.tryRead(), isEmpty);
      expect(next.disconnectReason, isNull);
      await next.close();
      expect([driver.detachments, driver.closes], [2, 1]);
      await expectLater(
          ALLBlue.open(endpoint), throwsA(isA<ALLBlueBusyException>()));
    });
  }

  test('validation, partial attach, transient retry and transferred cleanup',
      () async {
    final driver = _Driver(Transport.usb)..failAttach = 1;
    const retry = OpenRetry(
        maxAttempts: 2, delay: Duration.zero, timeout: Duration(seconds: 1));
    await expectLater(
        ALLBlue.open(CustomEndpoint(
            driver: driver,
            ringCapacity: -1,
            ownership: DriverOwnership.transferred)),
        throwsA(isA<ALLBlueInvalidArgException>()));
    expect([driver.attachments, driver.detachments, driver.closes], [0, 0, 0]);
    final channel =
        await ALLBlue.open(CustomEndpoint(driver: driver), retry: retry);
    expect([driver.attachments, driver.detachments, driver.closes], [2, 1, 0]);
    await channel.close();
    driver.failAttach = 1;
    await expectLater(
        ALLBlue.open(
            CustomEndpoint(
                driver: driver, ownership: DriverOwnership.transferred),
            retry: retry),
        throwsA(isA<ALLBlueBusyException>()));
    expect([driver.attachments, driver.detachments, driver.closes], [3, 3, 1]);
  });

  test('cancellation freezes active and queued receipts and allows next write',
      () async {
    final driver = _Driver(Transport.classic)..blockWrite = true;
    final ch = await ALLBlue.open(CustomEndpoint(driver: driver));
    addTearDown(ch.close);
    var submissions = 0;
    final result =
        ch.writeReport(Uint8List(5), onSubmitted: () => submissions++);
    final queued = ch.writeReport(Uint8List(2));
    await Future<void>.delayed(Duration.zero);
    await ch.cancelWrites();
    final a = await result;
    expect([
      a.confirmedBytes,
      a.submittedUnknownBytes,
      a.unsubmittedBytes,
      a.outcome
    ], [
      0,
      3,
      2,
      WriteOutcome.cancelled
    ]);
    expect((await queued).unsubmittedBytes, 2);
    expect(submissions, 0);
    driver.blockWrite = false;
    await ch.write(Uint8List(1));
    expect(driver.packets.map((p) => p.length), [3, 1]);
    driver.observesSubmission = false;
    expect(
        (await ch.writeReport(Uint8List(3), onSubmitted: () => submissions++))
            .submittedUnknownBytes,
        0);
    expect(submissions, 0);
  });

  test('typed GATT queries, source metadata, credit updates and terminal reads',
      () async {
    final driver = _Gatt();
    final ch = await ALLBlue.open(
        CustomEndpoint(driver: driver, writeMode: WriteMode.ivtFf03));
    final ble = ch as BleChannel;
    expect(await ble.readCharacteristic('ff01', serviceUuid: 'ff00'), [7]);
    expect((await ble.profileInfo()).writeUuid, 'ff02');
    final first = Completer<BleMtu>(), changed = Completer<BleMtu>();
    final watch = ble.watchMtu().listen((v) {
      if (!first.isCompleted) {
        first.complete(v);
      } else {
        changed.complete(v);
      }
    });
    expect((await first.future).attMtu, 23);
    driver.sink!.packet(ALLBluePacket(Uint8List.fromList([2, 8, 0]),
        kind: PacketKind.flowControl));
    expect((await changed.future).peerLimit, 8);
    expect((await ble.mtu()).effectivePayload, 8);
    await watch.cancel();
    final frame = ch.watchPackets().first;
    final write = ch.write(Uint8List(3));
    driver.sink!.packet(ALLBluePacket(Uint8List.fromList([1, 1]),
        kind: PacketKind.flowControl,
        serviceUuid: 'ff00',
        characteristicUuid: 'ff03'));
    expect((await frame).characteristicUuid, 'ff03');
    await write.timeout(const Duration(seconds: 1));
    final pending = expectLater(ble.readCharacteristic('pending'),
        throwsA(isA<ALLBlueDisconnectedException>()));
    await ch.close();
    await pending;
    driver.read.complete(Uint8List(0));
    await driver.dispose();
  });
}
