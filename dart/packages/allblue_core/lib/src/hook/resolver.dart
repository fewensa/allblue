import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:code_assets/code_assets.dart';
import 'package:path/path.dart' as p;

import 'archive_extract.dart';
import 'native_hashes.dart';
import 'target_spec.dart';

export 'target_spec.dart';

/// Callback signature for running `cargo` during source builds (injectable).
typedef SourceBuildRunner = Future<ProcessResult> Function(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
  required Map<String, String> environment,
});

/// Implements the RFC-0003 4-step pinned native library resolver.
final class NativeBinaryResolver {
  NativeBinaryResolver({
    this.version = kAllblueNativeVersion,
    Map<String, String>? hashes,
    Map<String, String>? environment,
    SourceBuildRunner? runProcess,
    HttpClient Function()? httpClientFactory,
  })  : hashes = hashes ?? nativeHashes,
        environment = environment ?? Platform.environment,
        _runProcess = runProcess ?? _defaultRunProcess,
        _httpClientFactory = httpClientFactory ?? HttpClient.new;

  final String version;
  final Map<String, String> hashes;
  final Map<String, String> environment;
  final SourceBuildRunner _runProcess;
  final HttpClient Function() _httpClientFactory;

  String get nativeProfile {
    final profile =
        environment['ALLBLUE_NATIVE_PROFILE']?.trim().toLowerCase() ?? 'full';
    if (!const {'full', 'wireless', 'bluetooth', 'net'}.contains(profile)) {
      throw NativeResolutionFailedException(
        'ALLBLUE_NATIVE_PROFILE must be full, wireless, bluetooth, or net',
      );
    }
    return profile;
  }

  String _assetName(NativeTargetSpec target, String profile) {
    final package = profile == 'full' ? 'allblue' : 'allblue-$profile';
    final assets = target.archiveChoices.map(
      (suffix) => '$package-v$version-$suffix',
    );
    return assets.firstWhere(hashes.containsKey, orElse: () => assets.last);
  }

  static Future<ProcessResult> _defaultRunProcess(
    String executable,
    List<String> arguments, {
    required String workingDirectory,
    required Map<String, String> environment,
  }) {
    return Process.run(
      executable,
      arguments,
      workingDirectory: workingDirectory,
      environment: environment,
    );
  }

  /// Resolves the cache root honoring `ALLBLUE_CACHE_DIR`.
  Directory cacheDirectory() {
    final override = environment['ALLBLUE_CACHE_DIR']?.trim();
    if (override != null && override.isNotEmpty) {
      return Directory(override);
    }
    if (Platform.isMacOS) {
      final home = environment['HOME'] ?? '';
      return Directory(p.join(home, 'Library', 'Caches', 'allblue'));
    }
    if (Platform.isWindows) {
      final localAppData =
          environment['LOCALAPPDATA'] ?? environment['USERPROFILE'] ?? '.';
      return Directory(p.join(localAppData, 'allblue', 'cache'));
    }
    final home = environment['HOME'] ?? '.';
    return Directory(p.join(home, '.cache', 'allblue'));
  }

  /// Executes the 4-step resolver for [target] given [packageRoot].
  Future<ResolvedNativeLibrary> resolve({
    required NativeTargetSpec target,
    required Uri packageRoot,
  }) async {
    final profile = nativeProfile;
    final libDir = environment['ALLBLUE_LIB_DIR']?.trim();
    if (libDir != null && libDir.isNotEmpty) {
      final found = _findInDirectory(Directory(libDir), target);
      if (found == null) {
        throw NativeResolutionFailedException(
          'ALLBLUE_LIB_DIR ($libDir) is missing ${target.libraryFileName} '
          'or ${target.ffiLibraryFileName}',
        );
      }
      return ResolvedNativeLibrary(
        linkMode: DynamicLoadingBundled(),
        file: found,
      );
    }

    final cache = cacheDirectory();
    final fromSource =
        environment['ALLBLUE_BUILD_FROM_SOURCE']?.trim().toLowerCase() ?? '';
    if (fromSource == '1' || fromSource == 'true') {
      final built = await _buildFromSource(
        cache: cache,
        target: target,
        packageRoot: packageRoot,
      );
      return ResolvedNativeLibrary(
        linkMode: DynamicLoadingBundled(),
        file: built,
      );
    }

    final asset = _assetName(target, profile);
    final legacy = asset == target.assetName(version);
    final cacheKey = legacy ? target.targetId : '$asset-${target.rustTriple}';
    final dest = Directory(
      p.join(cache.path, 'v$version', 'allblue', cacheKey),
    );
    final primary = File(
      p.joinAll([dest.path, ...target.primaryRelativePath.split('/')]),
    );
    if (await _isCacheVerified(dest, primary)) {
      return ResolvedNativeLibrary(
        linkMode:
            target.appleSdk == null ? DynamicLoadingBundled() : StaticLinking(),
        file: primary,
      );
    }

    final lockFile = File(
      p.join(cache.path, 'v$version-allblue-$cacheKey.lock'),
    );
    return _withFileLock(lockFile, () async {
      if (await _isCacheVerified(dest, primary)) {
        return ResolvedNativeLibrary(
          linkMode: target.appleSdk == null
              ? DynamicLoadingBundled()
              : StaticLinking(),
          file: primary,
        );
      }
      if (environment['ALLBLUE_OFFLINE']?.trim() == '1') {
        throw OfflineCacheMissException(
          'No verified offline cache at ${dest.path}',
        );
      }
      final expectedSha = hashes[asset]?.trim().toLowerCase();
      if (expectedSha == null ||
          !RegExp(r'^[0-9a-f]{64}$').hasMatch(expectedSha)) {
        throw MissingHashPinException(
          'No pinned SHA-256 hash recorded for $asset in lib/src/hook/native_hashes.dart',
        );
      }
      await _downloadAndExtract(
        cache: cache,
        dest: dest,
        target: target,
        asset: asset,
        expectedSha: expectedSha,
      );
      return ResolvedNativeLibrary(
        linkMode:
            target.appleSdk == null ? DynamicLoadingBundled() : StaticLinking(),
        file: primary,
      );
    });
  }

  /// Attempts to locate an already-built workspace library in a dev checkout.
  File? findWorkspaceDevLibrary({
    required NativeTargetSpec target,
    required Uri packageRoot,
  }) {
    final repoRoot = _findRepoRoot(packageRoot);
    if (repoRoot == null) {
      return null;
    }
    final targetDir = environment['CARGO_TARGET_DIR'] ??
        p.join(repoRoot.path, 'rust', 'target');
    final candidates = <Directory>[
      Directory(p.join(targetDir, target.rustTriple, 'release-ffi')),
      if (!target.isOhos) ...[
        Directory(p.join(targetDir, 'release-ffi')),
        Directory(p.join(targetDir, 'debug')),
      ],
    ];
    for (final dir in candidates) {
      final hit = _findInDirectory(dir, target);
      if (hit != null) {
        return hit;
      }
    }
    return null;
  }

  File? _findInDirectory(Directory dir, NativeTargetSpec target) {
    final candidates = <String>[
      p.join(dir.path, target.libraryFileName),
      p.join(dir.path, target.ffiLibraryFileName),
      p.joinAll([dir.path, ...target.primaryRelativePath.split('/')]),
    ];
    for (final candidate in candidates) {
      final file = File(candidate);
      if (file.existsSync()) {
        return file;
      }
    }
    return null;
  }

  Directory? _findRepoRoot(Uri packageRoot) {
    var current = Directory.fromUri(packageRoot);
    for (var depth = 0; depth < 6; depth++) {
      final manifest = File(p.join(current.path, 'rust', 'Cargo.toml'));
      if (manifest.existsSync()) {
        return current;
      }
      final parent = current.parent;
      if (parent.path == current.path) {
        break;
      }
      current = parent;
    }
    return null;
  }

  Future<File> _buildFromSource({
    required Directory cache,
    required NativeTargetSpec target,
    required Uri packageRoot,
  }) async {
    final repoRoot = _findRepoRoot(packageRoot);
    if (repoRoot == null) {
      throw NativeResolutionFailedException(
        'ALLBLUE_BUILD_FROM_SOURCE requires rust/Cargo.toml above '
        '${packageRoot.toFilePath()}',
      );
    }
    final lockFile = File(p.join(cache.path, '.lock'));
    return _withFileLock(lockFile, () async {
      final targetDir = environment['CARGO_TARGET_DIR'] ??
          p.join(repoRoot.path, 'rust', 'target');
      final args = <String>[
        'build',
        '--manifest-path',
        p.join(repoRoot.path, 'rust', 'Cargo.toml'),
        '-p',
        'allblue-ffi',
        '--profile',
        'release-ffi',
        '--target-dir',
        targetDir,
        if (target.isOhos) ...['--target', target.rustTriple],
      ];
      final profile = nativeProfile;
      if (profile != 'full') {
        args.addAll(['--no-default-features', '--features', profile]);
      }
      if (environment['ALLBLUE_OFFLINE']?.trim() == '1') {
        args.add('--offline');
      }
      final env = <String, String>{...environment, 'CARGO_BUILD_JOBS': '4'};
      final result = await _runProcess(
        'cargo',
        args,
        workingDirectory: repoRoot.path,
        environment: env,
      );
      if (result.exitCode != 0) {
        throw NativeResolutionFailedException(
          'cargo build failed (${result.exitCode}): ${result.stderr}',
        );
      }
      final outDir = Directory(
        p.join(
            targetDir, target.isOhos ? target.rustTriple : '', 'release-ffi'),
      );
      final built = _findInDirectory(outDir, target);
      if (built == null) {
        throw NativeResolutionFailedException(
          'cargo build did not produce ${target.ffiLibraryFileName} in '
          '${outDir.path}',
        );
      }
      final destDir = Directory(
        p.join(cache.path, 'from-source', version, profile, target.targetId),
      );
      await destDir.create(recursive: true);
      final nonce = _nonce();
      final temp = File(
        p.join(destDir.path, '${target.libraryFileName}.$nonce.tmp'),
      );
      final finalFile = File(p.join(destDir.path, target.libraryFileName));
      try {
        await built.copy(temp.path);
        await temp.rename(finalFile.path);
      } finally {
        if (temp.existsSync()) {
          await temp.delete();
        }
      }
      return finalFile;
    });
  }

  Future<bool> _isCacheVerified(Directory dest, File primary) async {
    final marker = File(p.join(dest.path, '.complete'));
    if (!marker.existsSync() || !primary.existsSync()) {
      return false;
    }
    try {
      final expected = (await marker.readAsString()).trim().toLowerCase();
      if (!RegExp(r'^[0-9a-f]{64}$').hasMatch(expected)) {
        return false;
      }
      final actual = await sha256File(primary);
      return actual == expected;
    } on FileSystemException {
      return false;
    }
  }

  Future<void> _downloadAndExtract({
    required Directory cache,
    required Directory dest,
    required NativeTargetSpec target,
    required String asset,
    required String expectedSha,
  }) async {
    final staging = Directory(p.join(cache.path, 'staging'));
    await staging.create(recursive: true);
    final nonce = _nonce();
    final archiveFile = File(p.join(staging.path, '$asset.tmp.$nonce'));
    final extractDir = Directory(p.join(staging.path, 'extract.$nonce'));

    final rawMirror =
        environment['ALLBLUE_MIRROR_URL']?.trim() ?? kDefaultAllblueMirrorUrl;
    final mirror = rawMirror.endsWith('/')
        ? rawMirror.substring(0, rawMirror.length - 1)
        : rawMirror;
    final url = Uri.parse('$mirror/v$version/$asset');

    try {
      await _downloadWithRetry(url, archiveFile);
      final actualSha = await sha256File(archiveFile);
      if (actualSha != expectedSha) {
        throw ChecksumMismatchException(
          'Checksum mismatch for $asset: expected $expectedSha, got $actualSha',
        );
      }
      await extractDir.create(recursive: true);
      await extractVerifiedArchive(
        archiveFile: archiveFile,
        destination: extractDir,
        isTarGz: target.isTarGz,
        requiredPath: target.primaryRelativePath,
        onlyRequired: target.appleSdk != null,
      );
      final extractedPrimary = File(
        p.joinAll([extractDir.path, ...target.primaryRelativePath.split('/')]),
      );
      final primarySha = await sha256File(extractedPrimary);
      final marker = File(p.join(extractDir.path, '.complete'));
      await marker.writeAsString('$primarySha\n', flush: true);

      await dest.parent.create(recursive: true);
      if (dest.existsSync()) {
        await dest.delete(recursive: true);
      }
      await extractDir.rename(dest.path);
    } finally {
      if (archiveFile.existsSync()) {
        await archiveFile.delete();
      }
      if (extractDir.existsSync()) {
        await extractDir.delete(recursive: true);
      }
    }
  }

  Future<void> _downloadWithRetry(Uri url, File output) async {
    const delays = <Duration>[
      Duration.zero,
      Duration(milliseconds: 500),
      Duration(milliseconds: 1500),
    ];
    Object? lastError;
    for (var i = 0; i < delays.length; i++) {
      if (delays[i] > Duration.zero) {
        await Future<void>.delayed(delays[i]);
      }
      final client = _httpClientFactory();
      client.connectionTimeout = const Duration(seconds: 10);
      try {
        final request = await client.getUrl(url);
        final response = await request.close().timeout(
              const Duration(seconds: 60),
            );
        if (response.statusCode >= 200 && response.statusCode < 300) {
          final sink = output.openWrite();
          try {
            var written = 0;
            await for (final chunk in response) {
              sink.add(chunk);
              written += chunk.length;
            }
            await sink.flush();
            if (response.contentLength >= 0 &&
                written != response.contentLength) {
              throw const HttpException('Incomplete download');
            }
            return;
          } finally {
            await sink.close();
          }
        }
        await response.drain<void>();
        final error = NativeResolutionFailedException(
          'HTTP ${response.statusCode} downloading $url',
        );
        if (response.statusCode < 500 || i == delays.length - 1) {
          throw error;
        }
        lastError = error;
      } on NativeResolutionFailedException {
        rethrow;
      } on Object catch (error) {
        lastError = error;
        if (i == delays.length - 1) {
          throw NativeResolutionFailedException(
            'Failed downloading $url: $error',
          );
        }
      } finally {
        client.close(force: true);
      }
    }
    throw NativeResolutionFailedException(
      'Failed downloading $url: $lastError',
    );
  }

  Future<T> _withFileLock<T>(File lockFile, Future<T> Function() action) async {
    await lockFile.parent.create(recursive: true);
    final raf = await lockFile.open(mode: FileMode.append);
    try {
      await raf.lock(FileLock.blockingExclusive);
      try {
        return await action();
      } finally {
        await raf.unlock();
      }
    } finally {
      await raf.close();
    }
  }

  static String _nonce() {
    final random = Random.secure();
    final suffix = random.nextInt(1 << 30).toRadixString(16);
    return '$pid.$suffix';
  }
}
