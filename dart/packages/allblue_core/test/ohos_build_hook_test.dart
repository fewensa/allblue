import 'dart:convert';
import 'dart:io';

import 'package:allblue_core/src/hook/resolver.dart';
import 'package:code_assets/code_assets.dart';
import 'package:crypto/crypto.dart';
import 'package:hooks/hooks.dart';
import 'package:test/test.dart';

import '../hook/build.dart' as hook;

void main() {
  const cases = [
    ('ohos', Architecture.arm64, 'arm64-v8a', null, null),
    ('ohos', Architecture.x64, 'x86_64', null, null),
    (
      'linux',
      Architecture.arm64,
      'arm64-v8a',
      'aarch64-linux-ohos-clang',
      null
    ),
    ('linux', Architecture.x64, 'x86_64', 'clang', 'ohos'),
  ];
  for (final (os, arch, abi, compilerName, override) in cases) {
    test(
        'bundles only liballblue.so for $os $abi (${compilerName ?? 'native'})',
        () async {
      final temp = await Directory.systemTemp.createTemp('allblue_ohos_hook_');
      addTearDown(() => temp.delete(recursive: true));
      final cache = temp.uri.resolve('cache/');
      final dest = cache.resolve('v$kAllblueNativeVersion/allblue/ohos-$abi/');
      final library = File.fromUri(dest.resolve('lib/liballblue.so'));
      await library.parent.create(recursive: true);
      final bytes = utf8.encode('verified OHOS $abi library');
      await library.writeAsBytes(bytes);
      await File.fromUri(dest.resolve('.complete'))
          .writeAsString(sha256.convert(bytes).toString());

      final compiler = compilerName == null
          ? null
          : CCompilerConfig(
              compiler: temp.uri.resolve(compilerName),
              linker: temp.uri.resolve('ld'),
              archiver: temp.uri.resolve('ar'),
            );
      final output = temp.uri.resolve('output.json');
      final builder = BuildInputBuilder()
        ..setupShared(
          packageRoot: Directory.current.uri,
          packageName: 'allblue_core',
          outputDirectoryShared: temp.uri.resolve('output/'),
          outputFile: output,
          userDefines: PackageUserDefines(
            workspacePubspec: PackageUserDefinesSource(
              basePath: temp.uri,
              defines: {
                'ALLBLUE_LIB_DIR': ' ',
                'ALLBLUE_BUILD_FROM_SOURCE': '0',
                'ALLBLUE_NATIVE_PROFILE': 'full',
                'ALLBLUE_CACHE_DIR': cache.toFilePath(),
                'ALLBLUE_OFFLINE': '1',
                if (override != null) 'ALLBLUE_TARGET_OS': override,
              },
            ),
          ),
        )
        ..setupBuildInput();
      builder.config.setupBuild(linkingEnabled: false);
      CodeAssetExtension(
        targetOS: OS.fromString(os),
        targetArchitecture: arch,
        linkModePreference: LinkModePreference.dynamic,
        cCompiler: compiler,
      ).setupBuildInput(builder);
      final input = File.fromUri(temp.uri.resolve('input.json'));
      await input.writeAsString(jsonEncode(builder.json));

      await hook.main(['--config=${input.path}']);

      final assets = BuildOutput(
        jsonDecode(await File.fromUri(output).readAsString())
            as Map<String, Object?>,
      ).assets.code;
      final asset = assets.single;
      expect(asset.id, 'package:allblue_core/$kAllblueAssetName');
      expect(asset.file, library.uri);
      expect(asset.linkMode, isA<DynamicLoadingBundled>());
    });
  }
}
