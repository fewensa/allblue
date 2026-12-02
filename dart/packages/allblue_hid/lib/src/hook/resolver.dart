import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:code_assets/code_assets.dart';

import 'archive_extract.dart';
import 'native_hashes.dart';
import 'sha256.dart';
import 'target_spec.dart';

export 'target_spec.dart';

/// Callback signature for running `cargo` during source builds (injectable).
typedef HidSourceBuildRunner = Future<ProcessResult> Function(
  String executable,
  List<String> arguments, {
  required String workingDirectory,
  required Map<String, String> environment,
});

/// Implements the RFC-0003 4-step pinned native library resolver for `allblue-hid`.
final class HidNativeBinaryResolver {
  HidNativeBinaryResolver({
    this.version = kAllblueHidNativeVersion,
    Map<String, String>? hashes,
    Map<String, String>? environment,
    HidSourceBuildRunner? runProcess,
    HttpClient Function()? httpClientFactory,
  })  : hashes = hashes ?? nativeHashes,
        environment = environment ?? Platform.environment,
        _runProcess = runProcess ?? _defaultRunProcess,
        _httpClientFactory = httpClientFactory ?? HttpClient.new;

  final String version;
  final Map<String, String> hashes;
  final Map<String, String> environment;
  final HidSourceBuildRunner _runProcess;
  final HttpClient Function() _httpClientFactory;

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
      return Directory(
          joinPath(<String>[home, 'Library', 'Caches', 'allblue']));
    }
    if (Platform.isWindows) {
      final localAppData =
          environment['LOCALAPPDATA'] ?? environment['USERPROFILE'] ?? '.';
      return Directory(joinPath(<String>[localAppData, 'allblue', 'cache']));
    }
    final home = environment['HOME'] ?? '.';
    return Directory(joinPath(<String>[home, '.cache', 'allblue']));
  }

  /// Executes the 4-step resolver for [target] given [packageRoot].
  Future<ResolvedHidNativeLibrary> resolve({
    required HidNativeTargetSpec target,
    required Uri packageRoot,
  }) async {
    final libDir = environment['ALLBLUE_LIB_DIR']?.trim();
    if (libDir != null && libDir.isNotEmpty) {
      final found = _findInDirectory(Directory(libDir), target);
      if (found == null) {
        throw HidNativeResolutionFailedException(
          'ALLBLUE_LIB_DIR ($libDir) is missing ${target.libraryFileName} '
          'or ${target.ffiLibraryFileName}',
        );
      }
      return ResolvedHidNativeLibrary(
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
      return ResolvedHidNativeLibrary(
        linkMode: DynamicLoadingBundled(),
        file: built,
      );
    }

    final dest = Directory(
      joinPath(
          <String>[cache.path, 'v$version', 'allblue-hid', target.targetId]),
    );
    final primary = File(
      joinPath(<String>[dest.path, ...target.primaryRelativePath.split('/')]),
    );
    if (await _isCacheVerified(dest, primary)) {
      return ResolvedHidNativeLibrary(
        linkMode:
            target.appleSdk == null ? DynamicLoadingBundled() : StaticLinking(),
        file: primary,
      );
    }

    final lockFile = File(
      joinPath(<String>[
        cache.path,
        'v$version-allblue-hid-${target.targetId}.lock',
      ]),
    );
    return _withFileLock(lockFile, () async {
      if (await _isCacheVerified(dest, primary)) {
        return ResolvedHidNativeLibrary(
          linkMode: target.appleSdk == null
              ? DynamicLoadingBundled()
              : StaticLinking(),
          file: primary,
        );
      }
      if (environment['ALLBLUE_OFFLINE']?.trim() == '1') {
        throw HidOfflineCacheMissException(
          'No verified offline cache at ${dest.path}',
        );
      }
      final asset = target.assetName(version);
      final expectedSha = hashes[asset]?.trim().toLowerCase();
      if (expectedSha == null ||
          !RegExp(r'^[0-9a-f]{64}$').hasMatch(expectedSha)) {
        throw HidMissingHashPinException(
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
      return ResolvedHidNativeLibrary(
        linkMode:
            target.appleSdk == null ? DynamicLoadingBundled() : StaticLinking(),
        file: primary,
      );
    });
  }

  /// Attempts to locate an already-built workspace library in a dev checkout.
  File? findWorkspaceDevLibrary({
    required HidNativeTargetSpec target,
    required Uri packageRoot,
  }) {
    final repoRoot = _findRepoRoot(packageRoot);
    if (repoRoot == null) {
      return null;
    }
    final targetDir = environment['CARGO_TARGET_DIR'] ??
        joinPath(<String>[repoRoot.path, 'rust', 'target']);
    final candidates = <Directory>[
      Directory(
          joinPath(<String>[targetDir, target.rustTriple, 'release-ffi'])),
      Directory(joinPath(<String>[targetDir, 'release-ffi'])),
      Directory(joinPath(<String>[targetDir, 'release'])),
      Directory(joinPath(<String>[targetDir, 'debug'])),
    ];
    for (final dir in candidates) {
      final hit = _findInDirectory(dir, target);
      if (hit != null) {
        return hit;
      }
    }
    return null;
  }

  File? _findInDirectory(Directory dir, HidNativeTargetSpec target) {
    final candidates = <String>[
      joinPath(<String>[dir.path, target.libraryFileName]),
      joinPath(<String>[dir.path, target.ffiLibraryFileName]),
      joinPath(<String>[dir.path, ...target.primaryRelativePath.split('/')]),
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
      final manifest = File(
        joinPath(<String>[current.path, 'rust', 'Cargo.toml']),
      );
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
    required HidNativeTargetSpec target,
    required Uri packageRoot,
  }) async {
    final repoRoot = _findRepoRoot(packageRoot);
    if (repoRoot == null) {
      throw HidNativeResolutionFailedException(
        'ALLBLUE_BUILD_FROM_SOURCE requires rust/Cargo.toml above '
        '${packageRoot.toFilePath()}',
      );
    }
    final lockFile = File(joinPath(<String>[cache.path, '.lock']));
    return _withFileLock(lockFile, () async {
      final targetDir = environment['CARGO_TARGET_DIR'] ??
          joinPath(<String>[repoRoot.path, 'rust', 'target']);
      final args = <String>[
        'build',
        '--manifest-path',
        joinPath(<String>[repoRoot.path, 'rust', 'Cargo.toml']),
        '-p',
        'allblue-hid-ffi',
        '--profile',
        'release-ffi',
        '--target-dir',
        targetDir,
      ];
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
        throw HidNativeResolutionFailedException(
          'cargo build failed (${result.exitCode}): ${result.stderr}',
        );
      }
      final outDir = Directory(joinPath(<String>[targetDir, 'release-ffi']));
      final built = _findInDirectory(outDir, target);
      if (built == null) {
        throw HidNativeResolutionFailedException(
          'cargo build did not produce ${target.ffiLibraryFileName} in '
          '${outDir.path}',
        );
      }
      final destDir = Directory(
        joinPath(<String>[cache.path, 'from-source', version, target.targetId]),
      );
      await destDir.create(recursive: true);
      final nonce = _nonce();
      final temp = File(
        joinPath(
            <String>[destDir.path, '${target.libraryFileName}.$nonce.tmp']),
      );
      final finalFile = File(
        joinPath(<String>[destDir.path, target.libraryFileName]),
      );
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
    final marker = File(joinPath(<String>[dest.path, '.complete']));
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
    required HidNativeTargetSpec target,
    required String asset,
    required String expectedSha,
  }) async {
    final staging = Directory(joinPath(<String>[cache.path, 'staging']));
    await staging.create(recursive: true);
    final nonce = _nonce();
    final archiveFile =
        File(joinPath(<String>[staging.path, '$asset.tmp.$nonce']));
    final extractDir =
        Directory(joinPath(<String>[staging.path, 'extract.$nonce']));

    final rawMirror = environment['ALLBLUE_MIRROR_URL']?.trim() ??
        kDefaultAllblueHidMirrorUrl;
    final mirror = rawMirror.endsWith('/')
        ? rawMirror.substring(0, rawMirror.length - 1)
        : rawMirror;
    final url = Uri.parse('$mirror/v$version/$asset');

    try {
      await _downloadWithRetry(url, archiveFile);
      final actualSha = await sha256File(archiveFile);
      if (actualSha != expectedSha) {
        throw HidChecksumMismatchException(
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
        joinPath(<String>[
          extractDir.path,
          ...target.primaryRelativePath.split('/')
        ]),
      );
      final primarySha = await sha256File(extractedPrimary);
      final marker = File(joinPath(<String>[extractDir.path, '.complete']));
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
        final error = HidNativeResolutionFailedException(
          'HTTP ${response.statusCode} downloading $url',
        );
        if (response.statusCode < 500 || i == delays.length - 1) {
          throw error;
        }
        lastError = error;
      } on HidNativeResolutionFailedException {
        rethrow;
      } on Object catch (error) {
        lastError = error;
        if (i == delays.length - 1) {
          throw HidNativeResolutionFailedException(
            'Failed downloading $url: $error',
          );
        }
      } finally {
        client.close(force: true);
      }
    }
    throw HidNativeResolutionFailedException(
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
