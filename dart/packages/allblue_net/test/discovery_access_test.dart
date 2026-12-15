@TestOn('linux')
library;

import 'dart:io';
import 'dart:isolate';

import 'package:allblue_core/allblue_core.dart' show ALLBlueException;
import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

Future<void> main([List<String> args = const []]) async {
  if (args.contains('probe')) {
    for (final interactive in [false, true]) {
      final expected = interactive
          ? ALLBlueErrorCode.cancelled
          : ALLBlueErrorCode.permission;
      try {
        await ALLBlueNet.discover(const NetDiscoveryOptions(),
                interactive: interactive)
            .drain<void>();
      } on ALLBlueException catch (error) {
        if (error.code == expected) continue;
        rethrow;
      }
      throw StateError(
          'Expected the native discovery fixture to report its interaction flag');
    }
    return;
  }
  test(
      'Net discovery forwards both interaction settings to the native provider',
      () async {
    final fixture =
        await Directory.systemTemp.createTemp('allblue-net-access-');
    addTearDown(() => fixture.delete(recursive: true));
    final sdk = File(Platform.resolvedExecutable).parent.parent;
    final build = await Process.run('cc', [
      '-shared',
      '-fPIC',
      '-I../../../c/include',
      '-I${sdk.path}/include',
      '../allblue_core/test/fixtures/bundled_library.c',
      '../allblue_core/test/fixtures/ohos_discovery.c',
      '../allblue_core/src/net_port.c',
      'test/fixtures/discovery_access.c',
      '-o',
      '${fixture.path}/liballblue.so',
    ]);
    expect(build.exitCode, 0, reason: '${build.stderr}');
    final result = await Process.run(Platform.resolvedExecutable, [
      '--packages=${(await Isolate.packageConfig)!.toFilePath()}',
      'test/discovery_access_test.dart',
      'probe',
    ], environment: {
      'ALLBLUE_LIB_DIR': fixture.path
    });
    expect(result.exitCode, 0, reason: '${result.stdout}\n${result.stderr}');
  });
}
