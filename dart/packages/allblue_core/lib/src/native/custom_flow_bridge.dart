import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../write_mode.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'native_port.dart';

/// Bridges a Dart [CustomFlowConfig] to `allblue_custom_flow_t`.
///
final class CustomFlowBridge {
  CustomFlowBridge(this.config, {bool loopback = false}) {
    if (loopback) {
      _callable =
          NativeCallable<AllblueFlowParseNative>.isolateLocal(_onFlowPacket);
      return;
    }
    final events = ReceivePort();
    _events = events;
    try {
      final port = NativePort(_library, events.sendPort);
      _port = port;
      _token = _library.lookupFunction<UintPtr Function(Pointer<Void>),
          int Function(Pointer<Void>)>(
        'allblue_dart_flow_open',
      )(port.context);
    } catch (_) {
      close();
      rethrow;
    }
  }

  final CustomFlowConfig config;
  NativeCallable<AllblueFlowParseNative>? _callable;
  DynamicLibrary get _library => AllblueNativeLibrary.instance.library;
  ReceivePort? _events;
  NativePort? _port;
  int _token = 0;
  int get token => _token;
  bool _closed = false;

  void bind(Pointer<AllblueChannel> channel) {
    if (_events == null) return;
    _library.lookupFunction<Void Function(UintPtr, Pointer<AllblueChannel>),
        void Function(int, Pointer<AllblueChannel>)>(
      'allblue_dart_flow_bind',
    )(_token, channel);
    final reply = _library.lookupFunction<Void Function(UintPtr, Int32, Int32),
        void Function(int, int, int)>(
      'allblue_dart_flow_reply',
    );
    _events!.listen((dynamic event) {
      if (_closed || event is! Uint8List) return;
      try {
        final decision = config.parsePacket(event);
        if (!_closed) reply(_token, decision.creditDelta, decision.newMtu ?? 0);
      } on Object {
        return;
      }
    });
  }

  /// Function pointer suitable for `allblue_custom_flow_t.parse_fn`.
  Pointer<NativeFunction<AllblueFlowParseNative>> get nativeFunction {
    if (_closed) {
      throw StateError('CustomFlowBridge has already been closed');
    }
    return _callable?.nativeFunction ??
        _library.lookup('allblue_dart_flow_post');
  }

  /// Allocates and initializes a versioned `allblue_custom_flow_t` struct.
  ///
  /// The caller MUST free the returned pointer with `calloc.free` once the
  /// native call copying the struct returns.
  Pointer<AllblueCustomFlow> allocStruct() {
    final ptr = calloc<AllblueCustomFlow>();
    ptr.ref
      ..structSize = sizeOf<AllblueCustomFlow>()
      ..initialCredits = config.initialCredits
      ..initialMtu = config.initialMtu
      ..parseFn = nativeFunction
      ..userData = Pointer.fromAddress(_token);
    return ptr;
  }

  void _onFlowPacket(
    Pointer<Uint8> data,
    int len,
    Pointer<Int32> outCreditDelta,
    Pointer<Int32> outNewMtu,
    Pointer<Void> userData,
  ) {
    if (_closed) {
      if (outCreditDelta != nullptr) {
        outCreditDelta.value = 0;
      }
      if (outNewMtu != nullptr) {
        outNewMtu.value = 0;
      }
      return;
    }
    try {
      final copy = (data == nullptr || len == 0)
          ? Uint8List(0)
          : Uint8List.fromList(data.asTypedList(len));
      final decision = config.parsePacket(copy);
      if (outCreditDelta != nullptr) {
        outCreditDelta.value = decision.creditDelta;
      }
      if (outNewMtu != nullptr) {
        final mtu = decision.newMtu;
        outNewMtu.value = (mtu != null && mtu > 0) ? mtu : 0;
      }
    } on Object {
      // Never throw across an FFI boundary.
      if (outCreditDelta != nullptr) {
        outCreditDelta.value = 0;
      }
      if (outNewMtu != nullptr) {
        outNewMtu.value = 0;
      }
    }
  }

  /// Releases the underlying [NativeCallable] once native code has drained it.
  void close() {
    if (_closed) {
      return;
    }
    _closed = true;
    _callable?.close();
    _port?.close();
    _events?.close();
  }
}
