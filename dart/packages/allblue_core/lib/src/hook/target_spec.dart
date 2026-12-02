import 'dart:io';

import 'package:code_assets/code_assets.dart';

/// Release version used for pinned native artifact resolution.
const kAllblueNativeVersion = '0.1.0';

/// Default release download mirror base URL.
const kDefaultAllblueMirrorUrl =
    'https://github.com/fewensa/allblue/releases/download';

/// Native asset identifier emitted by `hook/build.dart`.
const kAllblueAssetName = 'allblue_core_bindings';

/// Base exception for native binary resolution errors.
sealed class NativeResolverException implements Exception {
  const NativeResolverException(this.message);

  final String message;

  @override
  String toString() => '$runtimeType: $message';
}

/// Thrown when `ALLBLUE_OFFLINE=1` is set and no verified cache exists.
final class OfflineCacheMissException extends NativeResolverException {
  const OfflineCacheMissException(super.message);
}

/// Thrown when a downloaded artifact's SHA-256 does not match the pinned hash.
final class ChecksumMismatchException extends NativeResolverException {
  const ChecksumMismatchException(super.message);
}

/// Thrown when no SHA-256 pin is available for the requested target archive.
final class MissingHashPinException extends NativeResolverException {
  const MissingHashPinException(super.message);
}

/// Thrown when local overrides, source builds, or network downloads fail.
final class NativeResolutionFailedException extends NativeResolverException {
  const NativeResolutionFailedException(super.message);
}

/// Outcome returned by [NativeBinaryResolver.resolve].
final class ResolvedNativeLibrary {
  const ResolvedNativeLibrary({required this.linkMode, this.file});

  final LinkMode linkMode;
  final File? file;
}

/// Describes target naming and layout for a single native platform/arch pair.
final class NativeTargetSpec {
  const NativeTargetSpec({
    required this.targetId,
    required this.archiveSuffix,
    required this.isTarGz,
    required this.rustTriple,
    required this.primaryRelativePath,
    required this.libraryFileName,
    required this.ffiLibraryFileName,
    this.useLookupInProcess = false,
  });

  final String targetId;
  final String archiveSuffix;
  final bool isTarGz;
  final String rustTriple;
  final String primaryRelativePath;
  final String libraryFileName;
  final String ffiLibraryFileName;
  final bool useLookupInProcess;

  String assetName(String version) => 'allblue-v$version-$archiveSuffix';

  /// Maps Native Assets `(os, arch)` to the canonical RFC-0003 target layout.
  static NativeTargetSpec? forTarget(OS os, Architecture arch) {
    if (os == OS.linux) {
      final (targetId, triple) = switch (arch) {
        Architecture.x64 => ('linux-x86_64-gnu', 'x86_64-unknown-linux-gnu'),
        Architecture.arm64 => (
            'linux-aarch64-gnu',
            'aarch64-unknown-linux-gnu',
          ),
        Architecture.arm => (
            'linux-armv7-gnueabihf',
            'armv7-unknown-linux-gnueabihf',
          ),
        _ => (null, null),
      };
      if (targetId == null || triple == null) {
        return null;
      }
      return NativeTargetSpec(
        targetId: targetId,
        archiveSuffix: '$targetId.tar.gz',
        isTarGz: true,
        rustTriple: triple,
        primaryRelativePath: 'lib/liballblue.so',
        libraryFileName: 'liballblue.so',
        ffiLibraryFileName: 'liballblue_ffi.so',
      );
    }
    if (os == OS.macOS) {
      final triple = arch == Architecture.x64
          ? 'x86_64-apple-darwin'
          : 'aarch64-apple-darwin';
      return NativeTargetSpec(
        targetId: 'macos-universal',
        archiveSuffix: 'macos-universal.tar.gz',
        isTarGz: true,
        rustTriple: triple,
        primaryRelativePath: 'lib/liballblue.dylib',
        libraryFileName: 'liballblue.dylib',
        ffiLibraryFileName: 'liballblue_ffi.dylib',
      );
    }
    if (os == OS.windows) {
      final (targetId, triple) = switch (arch) {
        Architecture.x64 => ('windows-x86_64', 'x86_64-pc-windows-msvc'),
        Architecture.ia32 => ('windows-i686', 'i686-pc-windows-msvc'),
        Architecture.arm64 => ('windows-aarch64', 'aarch64-pc-windows-msvc'),
        _ => (null, null),
      };
      if (targetId == null || triple == null) {
        return null;
      }
      return NativeTargetSpec(
        targetId: targetId,
        archiveSuffix: '$targetId.zip',
        isTarGz: false,
        rustTriple: triple,
        primaryRelativePath: 'bin/allblue.dll',
        libraryFileName: 'allblue.dll',
        ffiLibraryFileName: 'allblue_ffi.dll',
      );
    }
    if (os == OS.android) {
      final (abi, triple) = switch (arch) {
        Architecture.arm64 => ('arm64-v8a', 'aarch64-linux-android'),
        Architecture.arm => ('armeabi-v7a', 'armv7-linux-androideabi'),
        Architecture.x64 => ('x86_64', 'x86_64-linux-android'),
        Architecture.ia32 => ('x86', 'i686-linux-android'),
        _ => (null, null),
      };
      if (abi == null || triple == null) {
        return null;
      }
      return NativeTargetSpec(
        targetId: 'android-universal',
        archiveSuffix: 'android-universal.aar',
        isTarGz: false,
        rustTriple: triple,
        primaryRelativePath: 'jni/$abi/liballblue.so',
        libraryFileName: 'liballblue.so',
        ffiLibraryFileName: 'liballblue_ffi.so',
      );
    }
    if (os == OS.iOS) {
      final triple =
          arch == Architecture.x64 ? 'x86_64-apple-ios' : 'aarch64-apple-ios';
      return NativeTargetSpec(
        targetId: 'apple-xcframework',
        archiveSuffix: 'apple-universal.xcframework.zip',
        isTarGz: false,
        rustTriple: triple,
        primaryRelativePath: 'ALLBlue.xcframework/Info.plist',
        libraryFileName: 'liballblue.a',
        ffiLibraryFileName: 'liballblue_ffi.a',
        useLookupInProcess: true,
      );
    }
    return null;
  }
}
