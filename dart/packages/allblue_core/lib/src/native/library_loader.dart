import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;

import '../exception.dart';
import 'bindings.dart';
import 'code_asset_library.dart';

/// Loads `liballblue` once per Dart Isolate and verifies the ABI v1 handshake.
final class AllblueNativeLibrary {
  AllblueNativeLibrary._(this.library, this.bindings);

  final DynamicLibrary library;
  final AllblueBindings bindings;

  static AllblueNativeLibrary? _instance;

  /// Returns the Isolate-local verified native library instance.
  static AllblueNativeLibrary get instance {
    final cached = _instance;
    if (cached != null) {
      return cached;
    }
    final lib = _openLibrary();
    final bindings = AllblueBindings(lib);
    final abi = bindings.abiVersion();
    if (abi != kAllblueAbiVersion) {
      throw ALLBlueInternalException(
        'Incompatible liballblue ABI version: expected $kAllblueAbiVersion, '
        'got $abi',
      );
    }
    final loaded = AllblueNativeLibrary._(lib, bindings);
    _instance = loaded;
    return loaded;
  }

  /// Whether this build dispatches platform operations to the OHOS host.
  bool get usesOhosHost => library.providesSymbol('allblue_ohos_register_host');

  /// Reads the thread-local error message recorded by the last failed FFI call.
  String lastErrorMessage() {
    final ptr = bindings.lastErrorMessage();
    if (ptr == nullptr) {
      return '';
    }
    return ptr.toDartString();
  }

  /// Reads the native library version string from `allblue_version_string()`.
  String versionString() {
    final ptr = bindings.versionString();
    if (ptr == nullptr) {
      return '';
    }
    return ptr.toDartString();
  }

  /// Checks a C ABI status code and throws the mapped [ALLBlueException].
  void checkStatus(int status) {
    if (status == 0) {
      return;
    }
    throw ALLBlueException.fromStatus(status, lastErrorMessage());
  }

  static DynamicLibrary _openLibrary() {
    final names = _platformLibraryNames();
    final overrideDir = Platform.environment['ALLBLUE_LIB_DIR']?.trim();
    if (overrideDir != null && overrideDir.isNotEmpty) {
      for (final name in names) {
        final fullPath = p.join(overrideDir, name);
        if (File(fullPath).existsSync()) {
          return DynamicLibrary.open(fullPath);
        }
      }
      throw ALLBlueInternalException(
        'ALLBLUE_LIB_DIR ($overrideDir) does not contain any of: '
        '${names.join(', ')}',
      );
    }

    Object? lastError;
    try {
      return openCodeAsset();
    } on Object catch (error) {
      lastError = error;
    }
    for (final name in [...stagedLibraryPaths(names), ...names]) {
      try {
        return DynamicLibrary.open(name);
      } on Object catch (error) {
        lastError = error;
      }
    }

    if (Platform.isMacOS || Platform.isIOS) {
      try {
        final proc = DynamicLibrary.process();
        if (proc.providesSymbol('allblue_abi_version')) {
          return proc;
        }
      } on Object catch (error) {
        lastError = error;
      }
    }

    throw ALLBlueInternalException(
      'Failed to load liballblue native library (${names.join(', ')}). '
      'Set ALLBLUE_LIB_DIR or build via Native Assets hook. Last error: '
      '$lastError',
    );
  }

  static List<String> _platformLibraryNames() {
    if (Platform.isWindows) {
      return const ['allblue.dll', 'allblue_ffi.dll'];
    }
    if (Platform.isMacOS || Platform.isIOS) {
      return const ['liballblue.dylib', 'liballblue_ffi.dylib'];
    }
    return const ['liballblue.so', 'liballblue_ffi.so'];
  }
}
