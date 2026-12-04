import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'package:ffi/ffi.dart';
import '../ble_channel.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class NativeBleMtu extends Struct {
  @Uint32()
  external int attMtu;
  @Uint32()
  external int maxWritePayload;
  @Uint32()
  external int peerLimit;
  @Uint32()
  external int effectivePayload;

  BleMtu copy() => BleMtu(
      attMtu: _observed(attMtu),
      maxWritePayload: _observed(maxWritePayload),
      peerLimit: _observed(peerLimit),
      effectivePayload: _observed(effectivePayload));
}

int? _observed(int n) => n == 0 ? null : n;
BleAdapterState _state(int n) => n >= 0 && n < BleAdapterState.values.length
    ? BleAdapterState.values[n]
    : BleAdapterState.unknown;

Future<BleAdapterState> nativeBleAdapterState() => Isolate.run(() {
      final lib = AllblueNativeLibrary.instance;
      return using((arena) {
        final out = arena<Int32>();
        final get = lib.library.lookupFunction<Int32 Function(Pointer<Int32>),
            int Function(Pointer<Int32>)>('allblue_ble_adapter_state');
        lib.checkStatus(get(out));
        return _state(out.value);
      });
    });

int _open(Pointer<AllblueChannel>? channel) {
  final lib = AllblueNativeLibrary.instance;
  return using((arena) {
    final out = arena<Pointer<Void>>();
    if (channel == null) {
      final open = lib.library.lookupFunction<
          Int32 Function(Pointer<Pointer<Void>>),
          int Function(
              Pointer<Pointer<Void>>)>('allblue_ble_watch_adapter_state');
      lib.checkStatus(open(out));
    } else {
      final open = lib.library.lookupFunction<
          Int32 Function(Pointer<AllblueChannel>, Pointer<Pointer<Void>>),
          int Function(Pointer<AllblueChannel>,
              Pointer<Pointer<Void>>)>('allblue_ble_watch_mtu');
      lib.checkStatus(open(channel, out));
    }
    return out.value.address;
  });
}

Stream<BleAdapterState> nativeBleAdapterChanges() =>
    _observe<BleAdapterState>(() => _open(null), false);

Stream<BleMtu> nativeBleMtuChanges(
        Pointer<AllblueChannel> Function() channel) =>
    _observe<BleMtu>(() => _open(channel()), true);

Future<Object> _next(int address, bool mtu) => Isolate.run(() {
      final lib = AllblueNativeLibrary.instance;
      final handle = Pointer<Void>.fromAddress(address);
      return using((arena) {
        if (mtu) {
          final out = arena<NativeBleMtu>();
          final next = lib.library.lookupFunction<
              Int32 Function(Pointer<Void>, Uint32, Pointer<NativeBleMtu>),
              int Function(Pointer<Void>, int,
                  Pointer<NativeBleMtu>)>('allblue_ble_mtu_next');
          lib.checkStatus(next(handle, 60000, out));
          return out.ref.copy();
        }
        final out = arena<Int32>();
        final next = lib.library.lookupFunction<
            Int32 Function(Pointer<Void>, Uint32, Pointer<Int32>),
            int Function(Pointer<Void>, int,
                Pointer<Int32>)>('allblue_ble_adapter_state_next');
        lib.checkStatus(next(handle, 60000, out));
        return _state(out.value);
      });
    });

Stream<T> _observe<T>(int Function() open, bool mtu) {
  late final StreamController<T> stream;
  int? address;
  bool cancelled = false;
  final done = Completer<void>();
  Future<void> pump() async {
    try {
      address = open();
      while (!cancelled) {
        try {
          final value = await _next(address!, mtu);
          if (!cancelled) stream.add(value as T);
        } on ALLBlueTimeoutException {
          continue;
        } on ALLBlueCancelledException {
          break;
        }
      }
    } catch (error, stack) {
      if (!cancelled) stream.addError(error, stack);
    } finally {
      final a = address;
      address = null;
      if (a != null) {
        AllblueNativeLibrary.instance.library.lookupFunction<
                Void Function(Pointer<Void>), void Function(Pointer<Void>)>(
            'allblue_ble_observer_free')(Pointer.fromAddress(a));
      }
      done.complete();
      unawaited(stream.close());
    }
  }

  stream = StreamController<T>(
      onListen: pump,
      onCancel: () async {
        cancelled = true;
        final a = address;
        if (a != null) {
          AllblueNativeLibrary.instance.library.lookupFunction<
                  Void Function(Pointer<Void>), void Function(Pointer<Void>)>(
              'allblue_ble_observer_cancel')(Pointer.fromAddress(a));
        }
        await done.future;
      });
  return stream.stream;
}
