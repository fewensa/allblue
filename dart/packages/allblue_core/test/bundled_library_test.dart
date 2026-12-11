@TestOn('linux')
library;

import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:test/test.dart';

void main() {
  test(
      'uses embedded callbacks and starts OHOS discovery without Native Assets',
      () async {
    final temporary = await Directory.systemTemp.createTemp('allblue-bundled-');
    addTearDown(() => temporary.delete(recursive: true));
    final root = Directory.current.absolute.uri;
    final fixtures = root.resolve('test/fixtures/');
    final sdk = File(Platform.resolvedExecutable).parent.parent;
    final build = await Process.run('cc', [
      '-shared',
      '-fPIC',
      '-I${sdk.path}/include',
      '-I${root.resolve('../../../c/include/').toFilePath()}',
      fixtures.resolve('bundled_library.c').toFilePath(),
      fixtures.resolve('ohos_discovery.c').toFilePath(),
      root.resolve('src/packet_port.c').toFilePath(),
      root.resolve('src/net_port.c').toFilePath(),
      '-o',
      '${temporary.path}/liballblue.so',
    ]);
    expect(build.exitCode, 0, reason: '${build.stderr}');

    // Run the VM directly, with no Dart build hooks or workspace-staged libs.
    final workspaceConfig = (await Isolate.packageConfig)!;
    final config = File('${temporary.path}/package_config.json');
    final packages = jsonDecode(
      await File.fromUri(workspaceConfig).readAsString(),
    ) as Map<String, Object?>;
    for (final package in (packages['packages'] as List<Object?>)
        .cast<Map<String, Object?>>()) {
      package['rootUri'] =
          workspaceConfig.resolve(package['rootUri'] as String).toString();
    }
    await config.writeAsString(jsonEncode(packages));
    final probe =
        await File.fromUri(fixtures.resolve('bundled_library_probe.dart'))
            .copy('${temporary.path}/probe.dart');
    final result = await Process.run(
      Platform.resolvedExecutable,
      ['--disable-dart-dev', '--packages=${config.path}', probe.path],
      workingDirectory: temporary.path,
      environment: {'ALLBLUE_LIB_DIR': '', 'LD_LIBRARY_PATH': temporary.path},
    );
    expect(result.exitCode, 0, reason: '${result.stdout}${result.stderr}');
  });
}
