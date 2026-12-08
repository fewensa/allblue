import 'dart:convert';
import 'dart:io';

import 'package:allblue_hid/src/hook/archive_extract.dart';
import 'package:allblue_hid/src/hook/resolver.dart';
import 'package:allblue_hid/src/hook/sha256.dart';
import 'package:code_assets/code_assets.dart';
import 'package:test/test.dart';

void main() {
  group('allblue_hid Native Assets resolver', () {
    test('sha256Bytes matches canonical FIPS 180-4 vectors', () {
      expect(
        sha256Bytes(const <int>[]),
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      );
      expect(
        sha256Bytes(utf8.encode('abc')),
        'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
      );
    });

    test('HidNativeTargetSpec maps desktop and mobile targets for allblue-hid',
        () {
      final linux = HidNativeTargetSpec.forTarget(OS.linux, Architecture.x64)!;
      expect(
        linux.assetName('0.2.10'),
        'allblue-hid-v0.2.10-linux-x86_64-gnu.tar.gz',
      );
      expect(linux.primaryRelativePath, 'lib/liballblue_hid.so');

      final ios = HidNativeTargetSpec.forTarget(OS.iOS, Architecture.arm64)!;
      expect(
        ios.assetName('0.2.10'),
        'allblue-hid-v0.2.10-apple-universal.xcframework.zip',
      );
      expect(ios.primaryRelativePath,
          'ALLBlueHid.xcframework/ios-arm64/ALLBlueHid.framework/ALLBlueHid');
      expect(ios.appleSdk, 'iphoneos');

      final android =
          HidNativeTargetSpec.forTarget(OS.android, Architecture.arm64)!;
      expect(android.primaryRelativePath, 'jni/arm64-v8a/liballblue_hid.so');
    });

    test('Step 1 ALLBLUE_LIB_DIR and Step 3 offline cache verification',
        () async {
      final temp = await Directory.systemTemp.createTemp('allblue_hid_test_');
      try {
        final target =
            HidNativeTargetSpec.forTarget(OS.linux, Architecture.x64)!;
        final libFile =
            File(joinPath(<String>[temp.path, 'liballblue_hid.so']));
        await libFile.writeAsBytes(<int>[1, 2, 3, 4]);

        final resolver = HidNativeBinaryResolver(
          environment: <String, String>{'ALLBLUE_LIB_DIR': temp.path},
        );
        final resolved = await resolver.resolve(
          target: target,
          packageRoot: temp.uri,
        );
        expect(resolved.file?.path, libFile.path);

        final offlineResolver = HidNativeBinaryResolver(
          environment: <String, String>{
            'ALLBLUE_CACHE_DIR': joinPath(<String>[temp.path, 'cache']),
            'ALLBLUE_OFFLINE': '1',
          },
        );
        await expectLater(
          offlineResolver.resolve(target: target, packageRoot: temp.uri),
          throwsA(isA<HidOfflineCacheMissException>()),
        );
      } finally {
        await temp.delete(recursive: true);
      }
    });

    test('validateSafeArchivePath rejects traversal and reserved names', () {
      expect(
        () => validateSafeArchivePath('../liballblue_hid.so'),
        throwsA(isA<HidArchiveSafetyException>()),
      );
      expect(
        () => validateSafeArchivePath('/etc/passwd'),
        throwsA(isA<HidArchiveSafetyException>()),
      );
      expect(
        () => validateSafeArchivePath('dir/CON.txt'),
        throwsA(isA<HidArchiveSafetyException>()),
      );
      expect(
        validateSafeArchivePath('lib/liballblue_hid.so'),
        <String>['lib', 'liballblue_hid.so'],
      );
    });
  });
}
