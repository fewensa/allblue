import 'dart:convert';
import 'dart:io';

import 'package:allblue_core/src/hook/archive_extract.dart';
import 'package:allblue_core/src/hook/resolver.dart';
import 'package:archive/archive.dart';
import 'package:code_assets/code_assets.dart';
import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;
import 'package:test/test.dart';

List<int> _buildTarGz(Map<String, List<int>> files) {
  final archive = Archive();
  for (final entry in files.entries) {
    archive.addFile(ArchiveFile(entry.key, entry.value.length, entry.value));
  }
  final tarBytes = TarEncoder().encode(archive);
  return const GZipEncoder().encode(tarBytes);
}

List<int> _buildZip(Map<String, List<int>> files) {
  final archive = Archive();
  for (final entry in files.entries) {
    archive.addFile(ArchiveFile(entry.key, entry.value.length, entry.value));
  }
  return ZipEncoder().encode(archive);
}

void main() {
  late Directory tempDir;

  setUp(() async {
    tempDir = await Directory.systemTemp.createTemp('allblue_hook_test_');
  });

  tearDown(() async {
    if (tempDir.existsSync()) {
      await tempDir.delete(recursive: true);
    }
  });

  group('NativeTargetSpec', () {
    test('maps desktop and mobile OS/architecture pairs accurately', () {
      final linuxX64 = NativeTargetSpec.forTarget(OS.linux, Architecture.x64)!;
      expect(linuxX64.targetId, 'linux-x86_64-gnu');
      expect(linuxX64.assetName('0.3.1'),
          'allblue-v0.3.1-linux-x86_64-gnu.tar.gz');
      expect(linuxX64.primaryRelativePath, 'lib/liballblue.so');

      final winX64 = NativeTargetSpec.forTarget(OS.windows, Architecture.x64)!;
      expect(winX64.targetId, 'windows-x86_64');
      expect(winX64.assetName('0.3.1'), 'allblue-v0.3.1-windows-x86_64.zip');
      expect(winX64.primaryRelativePath, 'bin/allblue.dll');

      final macArm = NativeTargetSpec.forTarget(OS.macOS, Architecture.arm64)!;
      expect(macArm.targetId, 'apple-macos-arm64_x86_64');
      expect(macArm.primaryRelativePath,
          'ALLBlue.xcframework/macos-arm64_x86_64/ALLBlue.framework/Versions/A/ALLBlue');

      final androidArm64 = NativeTargetSpec.forTarget(
        OS.android,
        Architecture.arm64,
      )!;
      expect(androidArm64.targetId, 'android-universal');
      expect(androidArm64.primaryRelativePath, 'jni/arm64-v8a/liballblue.so');

      final iosArm64 = NativeTargetSpec.forTarget(OS.iOS, Architecture.arm64)!;
      expect(iosArm64.appleSdk, 'iphoneos');
    });
  });

  test('keeps ordinary Linux targets when an OHOS SDK is installed', () {
    final compiler = tempDir.uri.resolve('bin/clang');
    final ndk = tempDir.uri.resolve('sdk/');
    final environment = {'OHOS_NDK_HOME': ndk.toFilePath()};
    final linux = NativeTargetSpec.forTarget(
      OS.linux,
      Architecture.x64,
      cCompiler: compiler,
      environment: environment,
    )!;
    expect(linux.rustTriple, 'x86_64-unknown-linux-gnu');

    final ohos = NativeTargetSpec.forTarget(
      OS.linux,
      Architecture.x64,
      cCompiler: ndk.resolve('bin/clang'),
      environment: environment,
    )!;
    expect(ohos.rustTriple, 'x86_64-unknown-linux-ohos');
    expect(
      NativeTargetSpec.forTarget(OS.fromString('ohos'), Architecture.arm),
      isNull,
    );
  });

  test('downloads and verifies the OHOS ARM64 archive', () async {
    final target =
        NativeTargetSpec.forTarget(OS.fromString('ohos'), Architecture.arm64)!;
    final bytes = _buildTarGz({
      'lib/liballblue.so': [42]
    });
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    final version = kAllblueNativeVersion;
    final asset = 'allblue-v$version-ohos-arm64-v8a.tar.gz';
    final requests = <String>[];
    server.listen((request) {
      requests.add(request.uri.path);
      request.response.add(bytes);
      request.response.close();
    });
    final resolver = NativeBinaryResolver(
      environment: {
        'ALLBLUE_CACHE_DIR': tempDir.path,
        'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}',
      },
      hashes: {asset: sha256.convert(bytes).toString()},
    );

    final result =
        await resolver.resolve(target: target, packageRoot: tempDir.uri);

    expect(requests, ['/v$version/$asset']);
    expect(result.file!.readAsBytesSync(), [42]);
    expect(result.linkMode, isA<DynamicLoadingBundled>());
  });

  test('OHOS source builds and workspace lookup use target Cargo output',
      () async {
    final target =
        NativeTargetSpec.forTarget(OS.fromString('ohos'), Architecture.arm64)!;
    final rust = Directory.fromUri(tempDir.uri.resolve('rust/'))..createSync();
    File.fromUri(rust.uri.resolve('Cargo.toml'))
        .writeAsStringSync('[workspace]');
    final host =
        File.fromUri(rust.uri.resolve('target/release-ffi/liballblue.so'));
    host.parent.createSync(recursive: true);
    host.writeAsStringSync('host library');
    final cross = File.fromUri(rust.uri.resolve(
      'target/aarch64-unknown-linux-ohos/release-ffi/liballblue.so',
    ));
    final resolver = NativeBinaryResolver(
      environment: {
        'ALLBLUE_BUILD_FROM_SOURCE': '1',
        'ALLBLUE_CACHE_DIR': tempDir.uri.resolve('cache/').toFilePath(),
      },
      runProcess: (executable, arguments,
          {required workingDirectory, required environment}) async {
        expect(executable, 'cargo');
        expect(arguments,
            containsAllInOrder(['--target', 'aarch64-unknown-linux-ohos']));
        cross.parent.createSync(recursive: true);
        cross.writeAsStringSync('OHOS library');
        return ProcessResult(0, 0, '', '');
      },
    );

    expect(
        resolver.findWorkspaceDevLibrary(
            target: target, packageRoot: tempDir.uri),
        isNull);
    final result =
        await resolver.resolve(target: target, packageRoot: tempDir.uri);
    expect(result.file!.readAsStringSync(), 'OHOS library');
    expect(
        resolver
            .findWorkspaceDevLibrary(target: target, packageRoot: tempDir.uri)!
            .uri,
        cross.uri);
  });

  test('selects the smallest pinned archive in the chosen mobile profile',
      () async {
    final android = NativeTargetSpec.forTarget(OS.android, Architecture.arm64)!;
    final ios = NativeTargetSpec.forTarget(OS.iOS, Architecture.arm64)!;
    final archives = {
      'allblue-v0.3.1-android-universal.aar': _buildZip({
        android.primaryRelativePath: [1]
      }),
      'allblue-v0.3.1-android-arm64.aar': _buildZip({
        android.primaryRelativePath: [2]
      }),
      'allblue-wireless-v0.3.1-android-arm64.aar': _buildZip({
        android.primaryRelativePath: [3]
      }),
      'allblue-wireless-v0.3.1-ios.xcframework.zip': _buildZip({
        ios.primaryRelativePath: [4]
      }),
    };
    final requests = <String>[];
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    server.listen((request) {
      final name = request.uri.pathSegments.last;
      requests.add(name);
      request.response.add(archives[name]!);
      request.response.close();
    });
    final hashes = archives.map(
      (name, bytes) => MapEntry(name, sha256.convert(bytes).toString()),
    );
    final environment = {
      'ALLBLUE_CACHE_DIR': tempDir.path,
      'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}',
    };
    Future<int> resolve(
        NativeBinaryResolver resolver, NativeTargetSpec target) async {
      final result =
          await resolver.resolve(target: target, packageRoot: tempDir.uri);
      return result.file!.readAsBytesSync().single;
    }

    final full = NativeBinaryResolver(environment: environment, hashes: hashes);
    final wireless = NativeBinaryResolver(
      environment: {...environment, 'ALLBLUE_NATIVE_PROFILE': 'wireless'},
      hashes: hashes,
    );
    final legacy = NativeBinaryResolver(
      environment: environment,
      hashes: {android.assetName('0.3.1'): hashes[android.assetName('0.3.1')]!},
    );
    expect(await resolve(full, android), 2);
    expect(await resolve(wireless, android), 3);
    expect(await resolve(wireless, ios), 4);
    expect(await resolve(legacy, android), 1);
    expect(await resolve(full, android), 2);
    expect(requests, [
      archives.keys.elementAt(1),
      archives.keys.elementAt(2),
      archives.keys.elementAt(3),
      archives.keys.first
    ]);
  });

  group('NativeBinaryResolver 4-step contract', () {
    final target = NativeTargetSpec.forTarget(OS.linux, Architecture.x64)!;

    test('Step 1: ALLBLUE_LIB_DIR resolves local library and fails if missing',
        () async {
      final libDir = Directory(p.join(tempDir.path, 'libs'))..createSync();
      final ffiLib = File(p.join(libDir.path, 'liballblue_ffi.so'))
        ..writeAsBytesSync(utf8.encode('fake-so'));

      final resolver = NativeBinaryResolver(
        environment: {'ALLBLUE_LIB_DIR': libDir.path},
        hashes: const {},
      );
      final resolved = await resolver.resolve(
        target: target,
        packageRoot: tempDir.uri,
      );
      expect(resolved.linkMode, isA<DynamicLoadingBundled>());
      expect(resolved.file!.path, ffiLib.path);

      final emptyDir = Directory(p.join(tempDir.path, 'empty'))..createSync();
      final missingResolver = NativeBinaryResolver(
        environment: {'ALLBLUE_LIB_DIR': emptyDir.path},
        hashes: const {},
      );
      await expectLater(
        missingResolver.resolve(target: target, packageRoot: tempDir.uri),
        throwsA(isA<NativeResolutionFailedException>()),
      );
    });

    test(
        'Step 2: ALLBLUE_BUILD_FROM_SOURCE invokes cargo with CARGO_BUILD_JOBS=4',
        () async {
      final repoRoot = Directory(p.join(tempDir.path, 'repo'))..createSync();
      final rustDir = Directory(p.join(repoRoot.path, 'rust'))..createSync();
      File(p.join(rustDir.path, 'Cargo.toml')).writeAsStringSync('[workspace]');
      final pkgRoot = Directory(
        p.join(repoRoot.path, 'dart', 'packages', 'allblue_core'),
      )..createSync(recursive: true);
      final cacheDir = Directory(p.join(tempDir.path, 'cache'));

      late List<String> capturedArgs;
      late Map<String, String> capturedEnv;

      final resolver = NativeBinaryResolver(
        environment: {
          'ALLBLUE_BUILD_FROM_SOURCE': '1',
          'ALLBLUE_CACHE_DIR': cacheDir.path,
        },
        runProcess: (executable, arguments,
            {required workingDirectory, required environment}) async {
          expect(executable, 'cargo');
          capturedArgs = arguments;
          capturedEnv = environment;
          final outDir = Directory(
            p.join(repoRoot.path, 'rust', 'target', 'release-ffi'),
          )..createSync(recursive: true);
          File(
            p.join(outDir.path, 'liballblue_ffi.so'),
          ).writeAsBytesSync(utf8.encode('compiled-so'));
          return ProcessResult(0, 0, '', '');
        },
      );

      final resolved = await resolver.resolve(
        target: target,
        packageRoot: pkgRoot.uri,
      );
      expect(capturedEnv['CARGO_BUILD_JOBS'], '4');
      expect(
          capturedArgs,
          containsAll(
              ['build', '-p', 'allblue-ffi', '--profile', 'release-ffi']));
      expect(resolved.file!.existsSync(), isTrue);
      expect(resolved.file!.readAsStringSync(), 'compiled-so');
    });

    test(
        'Step 3 & 4: offline cache miss fails fast; warm .complete cache succeeds offline',
        () async {
      final cacheDir = Directory(p.join(tempDir.path, 'cache'));
      final offlineResolver = NativeBinaryResolver(
        environment: {
          'ALLBLUE_CACHE_DIR': cacheDir.path,
          'ALLBLUE_OFFLINE': '1',
        },
        hashes: const {},
      );
      await expectLater(
        offlineResolver.resolve(target: target, packageRoot: tempDir.uri),
        throwsA(isA<OfflineCacheMissException>()),
      );

      // Populate warm verified .complete cache.
      final dest = Directory(
        p.join(cacheDir.path, 'v0.3.1', 'allblue', target.targetId),
      );
      final libFile = File(p.join(dest.path, 'lib', 'liballblue.so'))
        ..createSync(recursive: true)
        ..writeAsBytesSync(utf8.encode('cached-binary'));
      final digest = sha256.convert(libFile.readAsBytesSync()).toString();
      File(p.join(dest.path, '.complete')).writeAsStringSync('$digest\n');

      final resolved = await offlineResolver.resolve(
        target: target,
        packageRoot: tempDir.uri,
      );
      expect(resolved.file!.path, libFile.path);
    });

    test(
        'Step 4: downloads from mirror, verifies SHA-256, extracts, and caches',
        () async {
      final payload = utf8.encode('real-native-bytes');
      final archiveBytes = _buildTarGz({
        'lib/liballblue.so': payload,
        'include/allblue/allblue.h': utf8.encode('// header'),
      });
      final archiveSha = sha256.convert(archiveBytes).toString();
      final asset = target.assetName('0.3.1');

      var requestCount = 0;
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(server.close);
      server.listen((request) {
        requestCount++;
        if (request.uri.path == '/v0.3.1/$asset') {
          request.response
            ..statusCode = HttpStatus.ok
            ..headers.contentLength = archiveBytes.length
            ..add(archiveBytes);
        } else {
          request.response.statusCode = HttpStatus.notFound;
        }
        request.response.close();
      });

      final cacheDir = Directory(p.join(tempDir.path, 'cache'));
      final resolver = NativeBinaryResolver(
        environment: {
          'ALLBLUE_CACHE_DIR': cacheDir.path,
          'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}',
        },
        hashes: {asset: archiveSha},
      );

      final first = await resolver.resolve(
        target: target,
        packageRoot: tempDir.uri,
      );
      expect(requestCount, 1);
      expect(first.file!.readAsBytesSync(), payload);

      // Second resolve must hit warm .complete cache with zero HTTP calls.
      final second = await resolver.resolve(
        target: target,
        packageRoot: tempDir.uri,
      );
      expect(requestCount, 1);
      expect(second.file!.path, first.file!.path);
    });

    test('Step 4: rejects checksum mismatch and deletes temp staging archive',
        () async {
      final archiveBytes = _buildTarGz({
        'lib/liballblue.so': utf8.encode('tampered'),
      });
      final asset = target.assetName('0.3.1');

      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(server.close);
      server.listen((request) {
        request.response
          ..statusCode = HttpStatus.ok
          ..headers.contentLength = archiveBytes.length
          ..add(archiveBytes);
        request.response.close();
      });

      final cacheDir = Directory(p.join(tempDir.path, 'cache'));
      final resolver = NativeBinaryResolver(
        environment: {
          'ALLBLUE_CACHE_DIR': cacheDir.path,
          'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}',
        },
        hashes: {asset: '0' * 64},
      );

      await expectLater(
        resolver.resolve(target: target, packageRoot: tempDir.uri),
        throwsA(isA<ChecksumMismatchException>()),
      );
      final staging = Directory(p.join(cacheDir.path, 'staging'));
      expect(staging.listSync(), isEmpty);
    });
  });

  group('Archive extraction safety', () {
    test('rejects path traversal, absolute paths, and .complete collisions',
        () async {
      expect(
        () => validateSafeArchivePath('../escape.so'),
        throwsA(isA<ArchiveSafetyException>()),
      );
      expect(
        () => validateSafeArchivePath('/etc/passwd'),
        throwsA(isA<ArchiveSafetyException>()),
      );
      expect(
        () => validateSafeArchivePath('CON.txt'),
        throwsA(isA<ArchiveSafetyException>()),
      );

      final badZip = File(p.join(tempDir.path, 'bad.zip'))
        ..writeAsBytesSync(_buildZip({'.complete': utf8.encode('fake')}));
      final outDir = Directory(p.join(tempDir.path, 'out'))..createSync();
      await expectLater(
        extractVerifiedArchive(
          archiveFile: badZip,
          destination: outDir,
          isTarGz: false,
          requiredPath: 'bin/allblue.dll',
        ),
        throwsA(isA<ArchiveSafetyException>()),
      );
    });

    test('extracts valid Windows zip payload safely', () async {
      final goodZip = File(p.join(tempDir.path, 'good.zip'))
        ..writeAsBytesSync(
          _buildZip({'bin/allblue.dll': utf8.encode('dll-bytes')}),
        );
      final outDir = Directory(p.join(tempDir.path, 'out_win'))..createSync();
      await extractVerifiedArchive(
        archiveFile: goodZip,
        destination: outDir,
        isTarGz: false,
        requiredPath: 'bin/allblue.dll',
      );
      expect(
        File(p.join(outDir.path, 'bin', 'allblue.dll')).readAsStringSync(),
        'dll-bytes',
      );
    });
  });
}
