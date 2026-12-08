import 'dart:io';

import 'package:allblue_core/src/hook/resolver.dart';

import 'package:archive/archive.dart';
import 'package:code_assets/code_assets.dart';
import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

void main() {
  test('verifies one XCFramework and selects distinct SDK slices', () async {
    final cache = await Directory.systemTemp.createTemp();
    addTearDown(() => cache.delete(recursive: true));
    const paths = [
      'ALLBlue.xcframework/ios-arm64/ALLBlue.framework/ALLBlue',
      'ALLBlue.xcframework/ios-arm64_x86_64-simulator/ALLBlue.framework/ALLBlue',
      'ALLBlue.xcframework/macos-arm64_x86_64/ALLBlue.framework/Versions/A/ALLBlue',
    ];
    final zip = Archive();
    for (var i = 0; i < paths.length; i++) {
      zip.addFile(ArchiveFile(paths[i], 1, [i]));
    }
    // The real macOS framework also has symlink aliases.
    zip.addFile(ArchiveFile.symlink(
        'ALLBlue.xcframework/macos-arm64_x86_64/ALLBlue.framework/ALLBlue',
        'Versions/Current/ALLBlue'));
    final bytes = ZipEncoder().encode(zip);
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    const asset = 'allblue-v0.2.10-apple-universal.xcframework.zip';
    server.listen((request) {
      expect(request.uri.path, '/v0.2.10/$asset');
      request.response.add(bytes);
      request.response.close();
    });
    final resolver = NativeBinaryResolver(
      environment: {
        'ALLBLUE_CACHE_DIR': cache.path,
        'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}'
      },
      hashes: {asset: sha256.convert(bytes).toString()},
    );
    final targets = [
      NativeTargetSpec.forTarget(OS.iOS, Architecture.arm64,
          iosSdk: IOSSdk.iPhoneOS)!,
      NativeTargetSpec.forTarget(OS.iOS, Architecture.arm64,
          iosSdk: IOSSdk.iPhoneSimulator)!,
      NativeTargetSpec.forTarget(OS.macOS, Architecture.x64)!,
    ];
    for (var i = 0; i < targets.length; i++) {
      final result =
          await resolver.resolve(target: targets[i], packageRoot: cache.uri);
      expect(result.linkMode, isA<StaticLinking>());
      expect(result.file!.readAsBytesSync(), [i]);
    }
  });
}
