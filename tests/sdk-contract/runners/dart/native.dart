import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/src/native/ffi_channel.dart';
import 'package:allblue_hid/src/ffi/ffi_hid_device.dart';
import 'package:ffi/ffi.dart';

import 'runner.dart';

typedef Handle = Pointer<Void>;
typedef Slot = Pointer<Handle>;

class NativePeer implements Peer {
  final lib = DynamicLibrary.open(
    "${Platform.environment['ALLBLUE_LIB_DIR']}/libcontract_peer.${Platform.isMacOS ? 'dylib' : 'so'}",
  );
  final slot = calloc<Handle>();

  @override
  FfiALLBlueChannel open(int capacity, int mode, int mtu, bool fallback) {
    final open = lib
        .lookupFunction<
          Handle Function(Slot, Int32, Int32, Int32, Int32),
          Handle Function(Slot, int, int, int, int)
        >('fixture_open');
    return FfiALLBlueChannel.fromAddress(
      open(slot, capacity, mode, mtu, fallback ? 1 : 0).address,
    );
  }

  @override
  FfiALLBlueHidDevice openHid(int features) {
    final open = lib
        .lookupFunction<
          Handle Function(Slot, Int32),
          Handle Function(Slot, int)
        >('fixture_hid');
    return FfiALLBlueHidDevice.fromAddress(open(slot, features).address);
  }

  @override
  void control(String op, List<String> a) {
    final apply = lib
        .lookupFunction<
          Int32 Function(
            Handle,
            Pointer<Utf8>,
            Int32,
            Int32,
            Pointer<Uint8>,
            Size,
          ),
          int Function(Handle, Pointer<Utf8>, int, int, Pointer<Uint8>, int)
        >('fixture_control');
    final hasBytes = const {
      'PEER_PUSH_RX',
      'PEER_PUSH_FLOW',
      'PEER_SCHEDULE_RX',
      'PEER_SCHEDULE_FLOW',
      'PEER_FLOW_AFTER_TX',
      'PEER_INPUT',
      'ASSERT_PACKET',
      'ASSERT_OUTPUT',
    }.contains(op);
    final b = hasBytes ? bytes(a.last) : Uint8List(0);
    using((arena) {
      final ptr = arena<Uint8>(b.isEmpty ? 1 : b.length);
      ptr.asTypedList(b.length).setAll(0, b);
      final arg = a.isEmpty || hasBytes && a.length == 1
          ? 0
          : int.parse(a.first);
      final second = op == 'PEER_TX_RULE' ? int.parse(a[1]) : 0;
      equal(
        apply(
          slot.value,
          op.toNativeUtf8(allocator: arena),
          arg,
          second,
          ptr,
          b.length,
        ),
        0,
      );
    });
  }

  @override
  Future<void> waitForWifiJoin() async {
    final marker = File(Platform.environment['CONTRACT_WIFI_PENDING']!);
    final timer = Stopwatch()..start();
    while (!await marker.exists()) {
      if (timer.elapsed.inSeconds >= 3) throw StateError('Wi-Fi join never started');
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  }

  @override
  void join() =>
      lib.lookupFunction<Void Function(Handle), void Function(Handle)>(
        'contract_join',
      )(slot.value);
  @override
  void free() {
    lib.lookupFunction<Void Function(Handle), void Function(Handle)>(
      'contract_free',
    )(slot.value);
    calloc.free(slot);
  }
}

Future<void> main(List<String> args) =>
    run(args.first, File(args[1]).readAsStringSync(), NativePeer.new);
