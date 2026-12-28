import 'dart:ffi';
import 'dart:isolate';

typedef _Post = Int8 Function(Int64, Pointer<Dart_CObject>);
typedef _Release = Void Function(Pointer<Void>);

final class NativePort {
  NativePort(this.library, SendPort destination, {int name = 0}) {
    context = library.lookupFunction<
        Pointer<Void> Function(Int64, Pointer<NativeFunction<_Post>>, UintPtr),
        Pointer<Void> Function(int, Pointer<NativeFunction<_Post>>, int)>(
      'allblue_hid_dart_open',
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
  Pointer<NativeFunction<Void Function(Pointer<Void>)>> get bell =>
      library.lookup('allblue_hid_dart_bell');

  void own(Pointer<Void> handle, String release) {
    library.lookupFunction<
        Void Function(
            Pointer<Void>, Pointer<Void>, Pointer<NativeFunction<_Release>>),
        void Function(
            Pointer<Void>, Pointer<Void>, Pointer<NativeFunction<_Release>>)>(
      'allblue_hid_dart_own',
    )(context, handle, library.lookup(release));
  }

  void close() {
    if (context == nullptr) return;
    library.lookupFunction<_Release, void Function(Pointer<Void>)>(
      'allblue_hid_dart_close',
    )(context);
    context = nullptr;
    _events?.close();
  }
}
