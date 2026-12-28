import 'dart:ffi';
import 'dart:isolate';
import 'library_loader.dart';

typedef _Post = Int8 Function(Int64, Pointer<Dart_CObject>);
typedef _Release = Void Function(Pointer<Void>);

final class NativePort {
  NativePort(this.library, SendPort destination, {int name = 0}) {
    context = library.lookupFunction<
        Pointer<Void> Function(Int64, Pointer<NativeFunction<_Post>>, UintPtr),
        Pointer<Void> Function(int, Pointer<NativeFunction<_Post>>, int)>(
      'allblue_dart_open',
    )(destination.nativePort, NativeApi.postCObject, name);
    if (context == nullptr) throw StateError('Cannot start port cleanup');
  }

  factory NativePort.listen(DynamicLibrary library, void Function(int) notify) {
    final events = ReceivePort();
    try {
      final port = NativePort(library, events.sendPort).._events = events;
      events.listen((dynamic value) {
        if (value is int && value >= 0) notify(value);
      });
      return port;
    } catch (_) {
      events.close();
      rethrow;
    }
  }

  final DynamicLibrary library;
  late Pointer<Void> context;
  ReceivePort? _events;

  Future<void> closeInWorker() async {
    final address = context.address;
    if (address == 0) return;
    await _close(address);
    context = nullptr;
    _events?.close();
  }

  static Future<void> _close(int address) => Isolate.run(() {
        AllblueNativeLibrary.instance.library
            .lookupFunction<_Release, void Function(Pointer<Void>)>(
          'allblue_dart_close',
        )(Pointer.fromAddress(address));
      });

  void close() {
    if (context == nullptr) return;
    library.lookupFunction<_Release, void Function(Pointer<Void>)>(
      'allblue_dart_close',
    )(context);
    context = nullptr;
    _events?.close();
  }

  int subscriptions(Pointer<Void> channel, [Pointer<Void>? packets]) {
    return library.lookupFunction<
        Int32 Function(Pointer<Void>, Pointer<Void>, Pointer<Void>),
        int Function(Pointer<Void>, Pointer<Void>, Pointer<Void>)>(
      'allblue_dart_subscriptions',
    )(context, channel, packets ?? nullptr);
  }
}
