import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

import '../hid_exception.dart';
import 'code_asset_library.dart';
import 'hid_bindings.dart';

/// Loads `liballblue_hid` once per Dart Isolate.
final class AllblueHidNativeLibrary {
  AllblueHidNativeLibrary._(this.library, this.bindings);

  final DynamicLibrary library;
  final AllblueHidBindings bindings;

  static AllblueHidNativeLibrary? _instance;

  /// Returns the Isolate-local loaded `liballblue_hid` instance.
  static AllblueHidNativeLibrary get instance {
    final cached = _instance;
    if (cached != null) {
      return cached;
    }
    final lib = _openLibrary();
    final bindings = AllblueHidBindings(lib);
    final loaded = AllblueHidNativeLibrary._(lib, bindings);
    _instance = loaded;
    return loaded;
  }

  /// Reads the thread-local error message recorded by the last failed call.
  String lastErrorMessage() {
    final ptr = bindings.lastErrorMessage();
    if (ptr == nullptr) {
      return '';
    }
    return ptr.toDartString();
  }

  /// Checks a C ABI status code and throws the mapped [ALLBlueHidException].
  void checkStatus(int status) {
    if (status == 0) {
      return;
    }
    throw ALLBlueHidException.fromStatus(status, lastErrorMessage());
  }

  static DynamicLibrary _openLibrary() {
    final names = _platformLibraryNames();
    final sep = Platform.pathSeparator;
    final overrideDir = Platform.environment['ALLBLUE_LIB_DIR']?.trim();
    if (overrideDir != null && overrideDir.isNotEmpty) {
      final cleanDir = overrideDir.endsWith(sep)
          ? overrideDir.substring(0, overrideDir.length - 1)
          : overrideDir;
      for (final name in names) {
        final fullPath = '$cleanDir$sep$name';
        if (File(fullPath).existsSync()) {
          return DynamicLibrary.open(fullPath);
        }
      }
      throw ALLBlueHidInternalException(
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
        if (proc.providesSymbol('allblue_hid_devices')) {
          return proc;
        }
      } on Object catch (error) {
        lastError = error;
      }
    }

    throw ALLBlueHidInternalException(
      'Failed to load liballblue_hid native library (${names.join(', ')}). '
      'Set ALLBLUE_LIB_DIR or build via Native Assets hook. Last error: '
      '$lastError',
    );
  }

  static List<String> _platformLibraryNames() {
    if (Platform.isWindows) {
      return const <String>['allblue_hid.dll', 'allblue_hid_ffi.dll'];
    }
    if (Platform.isMacOS || Platform.isIOS) {
      return const <String>['liballblue_hid.dylib', 'liballblue_hid_ffi.dylib'];
    }
    return const <String>['liballblue_hid.so', 'liballblue_hid_ffi.so'];
  }
}
