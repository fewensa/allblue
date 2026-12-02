@TestOn('vm')
library;

import 'dart:io';
import 'dart:isolate';

import 'package:allblue_core/src/exception.dart';
import 'package:allblue_core/src/native/custom_loopback.dart';
import 'package:allblue_core/src/native/worker_isolate.dart';
import 'package:test/test.dart';

Future<void> main([List<String> args = const []]) async {
  if (args.contains('probe')) {
    final worker = ChannelIoWorker();
    try {
      for (final operation in <Future<Object?> Function()>[
        () => worker.read(0, 1, 0),
        () => CustomLoopbackChannel.open(),
      ]) {
        try {
          await operation().timeout(const Duration(seconds: 3));
        } on ALLBlueInternalException catch (error) {
          if (error.toString().contains('ALLBLUE_LIB_DIR')) continue;
          rethrow;
        }
        throw StateError('Worker started without a native library');
      }
    } finally {
      await worker.dispose();
    }
    return;
  }
  test('native workers report startup errors before the handshake', () async {
    // Set an invalid override only in the child so other FFI tests keep their library.
    final temp = await Directory.systemTemp.createTemp();
    addTearDown(() => temp.delete(recursive: true));
    final result = await Process.run(Platform.resolvedExecutable, [
      '--packages=${(await Isolate.packageConfig)!.toFilePath()}',
      'test/worker_startup_test.dart',
      'probe',
    ], environment: {
      'ALLBLUE_LIB_DIR': temp.path
    });
    expect(result.exitCode, 0, reason: '${result.stdout}\n${result.stderr}');
  });
}
