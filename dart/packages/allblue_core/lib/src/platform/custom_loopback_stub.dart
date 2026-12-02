import 'dart:typed_data';

import '../channel.dart';
import '../connection_state.dart';
import '../write_mode.dart';

/// Stub for [CustomLoopbackChannel] on platforms without `dart:ffi`.
final class CustomLoopbackChannel implements ALLBluePacketChannel {
  CustomLoopbackChannel._();

  static Future<CustomLoopbackChannel> open({
    int maxPacketSize = 20,
    int ringCapacity = 65536,
    WriteMode writeMode = WriteMode.chunked,
    bool echoWrites = false,
    bool initialWriteReady = true,
  }) {
    throw UnsupportedError(
      'CustomLoopbackChannel requires dart:ffi native runtime',
    );
  }

  Stream<Uint8List> get writtenPackets =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  List<Uint8List> get recordedWrites =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void pushData(Uint8List data) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void pushFlowControl(Uint8List frame) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void notifyWriteReady() =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void setWriteReady(bool ready) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void setMaxPacketSize(int mtu) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  void notifyState(ConnectionState nextState) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  ConnectionState get state =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  int get maxPacketSize =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<void> write(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode}) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  }) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<void> clearReadBuffer() =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Stream<ALLBluePacket> watchPackets() =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Stream<ConnectionState> watchState() =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');

  @override
  Future<void> close() =>
      throw UnsupportedError('CustomLoopbackChannel requires dart:ffi');
}
