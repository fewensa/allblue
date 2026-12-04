import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../channel.dart';
import '../exception.dart';
import '../open_retry.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class _Control extends Opaque {}

final class _Retry extends Struct {
  @Uint32()
  external int structSize;
  @Uint32()
  external int maxAttempts;
  @Uint32()
  external int delayMs;
  @Uint32()
  external int timeoutMs;
}

/// Copyable configuration for worker isolates. Only the caller isolate owns
/// the control. It releases it after the blocking open and any cancellation return.
final class NativeOpenRequest {
  const NativeOpenRequest(this.address, this.interactive);
  final int address;
  final bool interactive;
}

Future<ALLBlueChannel> withNativeOpenControl(
  OpenRetry? retry,
  OpenCancelToken? token,
  bool interactive,
  Future<ALLBlueChannel> Function(NativeOpenRequest request) open,
) async {
  retry?.validate();
  if (token?.isCancelled ?? false) {
    throw const ALLBlueCancelledException('Open cancelled');
  }
  if (retry == null && token == null) {
    return open(NativeOpenRequest(0, interactive));
  }
  final control = NativeOpenControl.create(retry);
  final stop = control.cancel;
  token?.addListener(stop);
  try {
    final channel = await open(NativeOpenRequest(control.address, interactive));
    if (token?.isCancelled ?? false) {
      await channel.close();
      throw const ALLBlueCancelledException('Open cancelled');
    }
    return channel;
  } finally {
    token?.removeListener(stop);
    control.dispose();
  }
}

final class NativeOpenControl {
  NativeOpenControl._(this._handle, this._cancel, this._free);

  final Pointer<_Control> _handle;
  final void Function(Pointer<_Control>) _cancel;
  final void Function(Pointer<_Control>) _free;

  int get address => _handle.address;
  void cancel() => _cancel(_handle);
  void dispose() => _free(_handle);

  factory NativeOpenControl.create([OpenRetry? retry]) {
    final lib = AllblueNativeLibrary.instance;
    final dll = lib.library;
    if (!dll.providesSymbol('allblue_open_control_new')) {
      throw const ALLBlueUnsupportedException(
        'Native library lacks open control',
      );
    }
    final create = dll.lookupFunction<
        Int32 Function(Pointer<_Retry>, Pointer<Pointer<_Control>>),
        int Function(Pointer<_Retry>,
            Pointer<Pointer<_Control>>)>('allblue_open_control_new');
    final cancel = dll.lookupFunction<Void Function(Pointer<_Control>),
        void Function(Pointer<_Control>)>('allblue_open_control_cancel');
    final free = dll.lookupFunction<Void Function(Pointer<_Control>),
        void Function(Pointer<_Control>)>('allblue_open_control_free');
    final handle = using((arena) {
      final out = arena<Pointer<_Control>>();
      Pointer<_Retry> options = nullptr;
      if (retry != null) {
        options = arena<_Retry>();
        options.ref
          ..structSize = sizeOf<_Retry>()
          ..maxAttempts = retry.maxAttempts
          ..delayMs = (retry.delay.inMicroseconds + 999) ~/ 1000
          ..timeoutMs = (retry.timeout.inMicroseconds + 999) ~/ 1000;
      }
      lib.checkStatus(create(options, out));
      return out.value;
    });
    return NativeOpenControl._(handle, cancel, free);
  }
}

final class NativeEndpointDescriptor extends Struct {
  @Uint32()
  external int structSize;
  @Int32()
  external int kind;
  external Pointer<Void> options;
}

final class _Options extends Struct {
  @Uint32()
  external int structSize;
  @Uint8()
  external int interactive;
  external Pointer<_Control> control;
}

typedef NativeEndpointCall<T> = T Function(
  AllblueNativeLibrary library,
  int kind,
  Pointer<Void> typedOptions,
  int Function(Pointer<Pointer<AllblueChannel>>) legacyOpen,
);

NativeEndpointCall<int> nativeOpen(NativeOpenRequest request) =>
    (lib, kind, typedOptions, legacy) => using((arena) {
          final out = arena<Pointer<AllblueChannel>>();
          lib.checkStatus(
            _openNativeEndpoint(
              lib,
              kind,
              typedOptions,
              request,
              out,
              () => legacy(out),
            ),
          );
          return out.value.address;
        });

/// Dispatch access and opening together while all typed option buffers are live.
int _openNativeEndpoint(
  AllblueNativeLibrary lib,
  int kind,
  Pointer<Void> typedOptions,
  NativeOpenRequest? request,
  Pointer<Pointer<AllblueChannel>> out,
  int Function() legacy,
) {
  if (!lib.library.providesSymbol('allblue_open_with_options')) {
    if (request != null && (request.interactive || request.address != 0)) {
      throw const ALLBlueUnsupportedException(
        'Native library lacks option-bearing open',
      );
    }
    return legacy();
  }
  final open = lib.library.lookupFunction<
      Int32 Function(
        Pointer<NativeEndpointDescriptor>,
        Pointer<_Options>,
        Pointer<Pointer<AllblueChannel>>,
      ),
      int Function(
        Pointer<NativeEndpointDescriptor>,
        Pointer<_Options>,
        Pointer<Pointer<AllblueChannel>>,
      )>('allblue_open_with_options');
  return using((arena) {
    final target = arena<NativeEndpointDescriptor>();
    target.ref
      ..structSize = sizeOf<NativeEndpointDescriptor>()
      ..kind = kind
      ..options = typedOptions;
    final options = arena<_Options>();
    options.ref
      ..structSize = sizeOf<_Options>()
      ..interactive = request?.interactive == true ? 1 : 0
      ..control = Pointer<_Control>.fromAddress(request?.address ?? 0);
    return open(target, options, out);
  });
}
