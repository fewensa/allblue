import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

// Resolve the image through Dart's asset mapping, including Flutter's renamed
// frameworks and the absolute dylib paths used by host-side tests.
@Native<Pointer<Utf8> Function()>(
    symbol: 'allblue_hid_last_error_message',
    assetId: 'package:allblue_hid/allblue_hid_bindings')
external Pointer<Utf8> _assetSymbol();

final class _ImageInfo extends Struct {
  external Pointer<Utf8> path;
  external Pointer<Void> base;
  external Pointer<Void> symbolName;
  external Pointer<Void> symbolAddress;
}

DynamicLibrary openCodeAsset() {
  final address =
      Native.addressOf<NativeFunction<Pointer<Utf8> Function()>>(_assetSymbol);
  if (Platform.isWindows) return _windowsImage(address.cast());
  final info = calloc<_ImageInfo>();
  try {
    final image = DynamicLibrary.process().lookupFunction<
        Int32 Function(Pointer<Void>, Pointer<_ImageInfo>),
        int Function(Pointer<Void>, Pointer<_ImageInfo>)>('dladdr');
    if (image(address.cast(), info) == 0) {
      throw StateError('Cannot locate native code asset');
    }
    return DynamicLibrary.open(info.ref.path.toDartString());
  } finally {
    calloc.free(info);
  }
}

DynamicLibrary _windowsImage(Pointer<Void> address) {
  final kernel = DynamicLibrary.open('kernel32.dll');
  final fromAddress = kernel.lookupFunction<
      Int32 Function(Uint32, Pointer<Void>, Pointer<Pointer<Void>>),
      int Function(
          int, Pointer<Void>, Pointer<Pointer<Void>>)>('GetModuleHandleExW');
  final fileName = kernel.lookupFunction<
      Uint32 Function(Pointer<Void>, Pointer<Utf16>, Uint32),
      int Function(Pointer<Void>, Pointer<Utf16>, int)>('GetModuleFileNameW');
  final module = calloc<Pointer<Void>>();
  // Extended-length Windows paths are limited to 32,767 UTF-16 code units.
  const capacity = 32768;
  final buffer = calloc<Uint16>(capacity).cast<Utf16>();
  try {
    const fromAddressUnchangedRefcount = 0x4 | 0x2;
    if (fromAddress(fromAddressUnchangedRefcount, address, module) == 0) {
      throw StateError('Cannot locate native code asset module');
    }
    final length = fileName(module.value, buffer, capacity);
    if (length == 0 || length == capacity) {
      throw StateError('Cannot read native code asset path');
    }
    return DynamicLibrary.open(buffer.toDartString(length: length));
  } finally {
    calloc.free(buffer);
    calloc.free(module);
  }
}

/// Finds a CLI-staged library when the runner does not supply an asset mapping.
Iterable<String> stagedLibraryPaths(List<String> names) sync* {
  final roots = {Directory.current.absolute.uri};
  if (Platform.script.scheme == 'file') roots.add(Platform.script.resolve('.'));
  final visited = <Uri>{};
  for (var root in roots) {
    while (visited.add(root)) {
      for (final name in names) {
        final file = File.fromUri(root.resolve('.dart_tool/lib/$name'));
        if (file.existsSync()) yield file.path;
      }
      root = root.resolve('../');
    }
  }
}
