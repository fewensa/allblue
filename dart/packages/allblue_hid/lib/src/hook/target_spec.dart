import 'dart:io';

import 'package:code_assets/code_assets.dart';

/// Release version used for pinned `allblue-hid` native artifact resolution.
const kAllblueHidNativeVersion = '0.2.11';

/// Default release download mirror base URL.
const kDefaultAllblueHidMirrorUrl =
    'https://github.com/fewensa/allblue/releases/download';

/// Native asset identifier emitted by `allblue_hid/hook/build.dart`.
const kAllblueHidAssetName = 'allblue_hid_bindings';

/// Base exception for HID native binary resolution errors.
sealed class HidNativeResolverException implements Exception {
  const HidNativeResolverException(this.message);

  final String message;

  @override
  String toString() => '$runtimeType: $message';
}

/// Thrown when `ALLBLUE_OFFLINE=1` is set and no verified cache exists.
final class HidOfflineCacheMissException extends HidNativeResolverException {
  const HidOfflineCacheMissException(super.message);
}

/// Thrown when a downloaded archive's SHA-256 does not match the pinned hash.
final class HidChecksumMismatchException extends HidNativeResolverException {
  const HidChecksumMismatchException(super.message);
}

/// Thrown when no SHA-256 pin is available for the requested target archive.
final class HidMissingHashPinException extends HidNativeResolverException {
  const HidMissingHashPinException(super.message);
}

/// Thrown when local overrides, source builds, or network downloads fail.
final class HidNativeResolutionFailedException
    extends HidNativeResolverException {
  const HidNativeResolutionFailedException(super.message);
}

/// Outcome returned by [HidNativeBinaryResolver.resolve].
final class ResolvedHidNativeLibrary {
  const ResolvedHidNativeLibrary({required this.linkMode, this.file});

  final LinkMode linkMode;
  final File? file;
}

/// Describes target naming and layout for `allblue-hid` on one OS/arch pair.
final class HidNativeTargetSpec {
  const HidNativeTargetSpec({
    required this.targetId,
    required this.archiveSuffix,
    required this.isTarGz,
    required this.rustTriple,
    required this.primaryRelativePath,
    required this.libraryFileName,
    required this.ffiLibraryFileName,
    this.appleSdk,
  });

  final String targetId;
  final String archiveSuffix;
  final bool isTarGz;
  final String rustTriple;
  final String primaryRelativePath;
  final String libraryFileName;
  final String ffiLibraryFileName;
  final String? appleSdk;

  String assetName(String version) => 'allblue-hid-v$version-$archiveSuffix';

  /// Maps Native Assets `(os, arch)` to the canonical RFC-0003 target layout.
  static HidNativeTargetSpec? forTarget(OS os, Architecture arch,
      {IOSSdk? iosSdk}) {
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
      return HidNativeTargetSpec(
        targetId: targetId,
        archiveSuffix: '$targetId.tar.gz',
        isTarGz: true,
        rustTriple: triple,
        primaryRelativePath: 'lib/liballblue_hid.so',
        libraryFileName: 'liballblue_hid.so',
        ffiLibraryFileName: 'liballblue_hid_ffi.so',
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
      return HidNativeTargetSpec(
        targetId: targetId,
        archiveSuffix: '$targetId.zip',
        isTarGz: false,
        rustTriple: triple,
        primaryRelativePath: 'bin/allblue_hid.dll',
        libraryFileName: 'allblue_hid.dll',
        ffiLibraryFileName: 'allblue_hid_ffi.dll',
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
      return HidNativeTargetSpec(
        targetId: 'android-universal',
        archiveSuffix: 'android-universal.aar',
        isTarGz: false,
        rustTriple: triple,
        primaryRelativePath: 'jni/$abi/liballblue_hid.so',
        libraryFileName: 'liballblue_hid.so',
        ffiLibraryFileName: 'liballblue_hid_ffi.so',
      );
    }
    if (os == OS.iOS || os == OS.macOS) {
      final mac = os == OS.macOS;
      final simulator = iosSdk == IOSSdk.iPhoneSimulator;
      if (arch != Architecture.arm64 &&
          !(arch == Architecture.x64 && (mac || simulator))) {
        return null;
      }
      final cpu = arch == Architecture.arm64 ? 'aarch64' : 'x86_64';
      final slice = mac
          ? 'macos-arm64_x86_64'
          : simulator
              ? 'ios-arm64_x86_64-simulator'
              : 'ios-arm64';
      final binary = mac ? 'Versions/A/ALLBlueHid' : 'ALLBlueHid';
      return HidNativeTargetSpec(
        targetId: 'apple-$slice',
        archiveSuffix: 'apple-universal.xcframework.zip',
        isTarGz: false,
        rustTriple: mac
            ? '$cpu-apple-darwin'
            : simulator && arch == Architecture.arm64
                ? '$cpu-apple-ios-sim'
                : '$cpu-apple-ios',
        primaryRelativePath:
            'ALLBlueHid.xcframework/$slice/ALLBlueHid.framework/$binary',
        libraryFileName: 'liballblue_hid.dylib',
        ffiLibraryFileName: 'liballblue_hid_ffi.dylib',
        appleSdk: mac
            ? 'macosx'
            : simulator
                ? 'iphonesimulator'
                : 'iphoneos',
      );
    }
    return null;
  }
}
