import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../write_mode.dart';
import 'bindings.dart';

/// Bridges a Dart [CustomFlowConfig] to `allblue_custom_flow_t`.
///
/// The [NativeCallable.isolateLocal] callback lives on the caller Isolate while
/// blocking channel writes execute on the background I/O worker Isolate,
/// allowing synchronous credit/MTU updates without deadlocking writes.
///
/// Call [close] strictly AFTER native replacement (`allblue_channel_set_custom_flow`)
/// or `allblue_channel_close` has drained all active invocations.
final class CustomFlowBridge {
  CustomFlowBridge(this.config) {
    _callable = NativeCallable<AllblueFlowParseNative>.isolateLocal(
      _onFlowPacket,
    );
  }

  final CustomFlowConfig config;
  late final NativeCallable<AllblueFlowParseNative> _callable;
  bool _closed = false;

  /// Function pointer suitable for `allblue_custom_flow_t.parse_fn`.
  Pointer<NativeFunction<AllblueFlowParseNative>> get nativeFunction {
    if (_closed) {
      throw StateError('CustomFlowBridge has already been closed');
    }
    return _callable.nativeFunction;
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
      ..userData = nullptr;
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
    _callable.close();
  }
}
