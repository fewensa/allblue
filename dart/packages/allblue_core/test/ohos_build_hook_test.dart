import 'dart:convert';
import 'dart:io';

import 'package:allblue_core/src/hook/resolver.dart';
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';
import 'package:test/test.dart';

import '../hook/build.dart' as hook;

Future<Iterable<CodeAsset>> _runHook(
  Directory temp, {
  String os = 'linux',
  String? compilerPath,
  Map<String, Object?> defines = const {},
}) async {
  final compiler = compilerPath == null ? null : temp.uri.resolve(compilerPath);
  final library = File.fromUri(temp.uri.resolve('liballblue.so'));
  await library.writeAsString('desktop Linux library fixture');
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
          defines: {'ALLBLUE_LIB_DIR': temp.path, ...defines},
        ),
      ),
    )
    ..setupBuildInput();
  builder.config.setupBuild(linkingEnabled: false);
  CodeAssetExtension(
    targetOS: OS.linux,
    targetArchitecture: Architecture.current,
    linkModePreference: LinkModePreference.dynamic,
    cCompiler: compiler == null
        ? null
        : CCompilerConfig(
            compiler: compiler,
            linker: compiler.resolve('ld.lld'),
            archiver: compiler.resolve('llvm-ar'),
          ),
  ).setupBuildInput(builder);
  // Set the wire value directly so the test also runs with code_assets
  // versions that cannot construct OS.ohos.
  final extensions = builder.config.json['extensions'] as Map<String, Object?>;
  final code = extensions['code_assets'] as Map<String, Object?>;
  code['target_os'] = os;
  final input = File.fromUri(temp.uri.resolve('input.json'));
  await input.writeAsString(jsonEncode(builder.json));

  await hook.main(['--config=${input.path}']);

  return BuildOutput(
    jsonDecode(await File.fromUri(output).readAsString())
        as Map<String, Object?>,
  ).assets.code;
}

void main() {
  late Directory temp;
  setUp(() async {
    temp = await Directory.systemTemp.createTemp('allblue_ohos_hook_');
    addTearDown(() => temp.delete(recursive: true));
  });

  test('an explicit OHOS target emits no code assets', () async {
    expect(await _runHook(temp, os: 'ohos'), isEmpty);
  });

  test('Metaprint Linux-reported DevEco clang emits no code assets', () async {
    const compiler =
        'DevEco-Studio.app/Contents/sdk/default/openharmony/native/llvm/bin/clang';
    expect(await _runHook(temp, compilerPath: compiler), isEmpty);
  });

  test('a renamed SDK with an OHOS sysroot emits no code assets', () async {
    await Directory.fromUri(
      temp.uri.resolve('sdk/sysroot/usr/lib/aarch64-linux-ohos/'),
    ).create(recursive: true);
    expect(await _runHook(temp, compilerPath: 'sdk/llvm/bin/clang'), isEmpty);
  });

  test('OHOS SDK wrapper and explicit target override emit no code assets',
      () async {
    expect(await _runHook(temp, compilerPath: 'aarch64-linux-ohos-clang'),
        isEmpty);
    expect(
        await _runHook(temp, defines: {'ALLBLUE_TARGET_OS': 'ohos'}), isEmpty);
  });

  test('ordinary Linux still builds and bundles its assets', () async {
    final assets = await _runHook(temp, defines: {
      'OHOS_NDK_HOME': temp.uri.resolve('sdk/').toFilePath(),
    });
    expect(
        assets.map((asset) => asset.id),
        unorderedEquals([
          'package:allblue_core/packet_port',
          'package:allblue_core/$kAllblueAssetName',
        ]));
  }, skip: !Platform.isLinux);
}
