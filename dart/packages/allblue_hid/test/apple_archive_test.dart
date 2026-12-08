import 'dart:io';

import 'package:allblue_hid/src/hook/resolver.dart';
import 'package:allblue_hid/src/hook/sha256.dart';
import 'package:archive/archive.dart';
import 'package:code_assets/code_assets.dart';

import 'package:test/test.dart';

void main() {
  test('verifies one XCFramework and selects distinct SDK slices', () async {
    final cache = await Directory.systemTemp.createTemp();
    addTearDown(() => cache.delete(recursive: true));
    const paths = [
      'ALLBlueHid.xcframework/ios-arm64/ALLBlueHid.framework/ALLBlueHid',
      'ALLBlueHid.xcframework/ios-arm64_x86_64-simulator/ALLBlueHid.framework/ALLBlueHid',
      'ALLBlueHid.xcframework/macos-arm64_x86_64/ALLBlueHid.framework/Versions/A/ALLBlueHid',
    ];
    final zip = Archive();
    for (var i = 0; i < paths.length; i++) {
      zip.addFile(ArchiveFile(paths[i], 1, [i]));
    }
    // The real macOS framework also has symlink aliases.
    zip.addFile(ArchiveFile.symlink(
        'ALLBlueHid.xcframework/macos-arm64_x86_64/ALLBlueHid.framework/ALLBlueHid',
        'Versions/Current/ALLBlueHid'));
    final bytes = ZipEncoder().encode(zip);
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    const asset = 'allblue-hid-v0.2.10-apple-universal.xcframework.zip';
    server.listen((request) {
      expect(request.uri.path, '/v0.2.10/$asset');
      request.response.add(bytes);
      request.response.close();
    });
    final resolver = HidNativeBinaryResolver(
      environment: {
        'ALLBLUE_CACHE_DIR': cache.path,
        'ALLBLUE_MIRROR_URL': 'http://127.0.0.1:${server.port}'
      },
      hashes: {asset: sha256Bytes(bytes)},
    );
    final targets = [
      HidNativeTargetSpec.forTarget(OS.iOS, Architecture.arm64,
          iosSdk: IOSSdk.iPhoneOS)!,
      HidNativeTargetSpec.forTarget(OS.iOS, Architecture.arm64,
          iosSdk: IOSSdk.iPhoneSimulator)!,
      HidNativeTargetSpec.forTarget(OS.macOS, Architecture.x64)!,
    ];
    for (var i = 0; i < targets.length; i++) {
      final result =
          await resolver.resolve(target: targets[i], packageRoot: cache.uri);
      expect(result.linkMode, isA<StaticLinking>());
      expect(result.file!.readAsBytesSync(), [i]);
    }
  });
}
