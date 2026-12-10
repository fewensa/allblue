@TestOn('linux')
library;

import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:test/test.dart';

void main() {
  test('loads the packaged liballblue_hid.so without Native Assets', () async {
    final temporary =
        await Directory.systemTemp.createTemp('allblue-hid-bundled-');
    addTearDown(() => temporary.delete(recursive: true));
    final source = File('${temporary.path}/hid.c');
    await source.writeAsString('''
const char *allblue_hid_last_error_message(void) { return "bundled HID fixture"; }
#define STUB(name) void allblue_hid_##name(void) {}
STUB(clear_read_buffer)
STUB(close)
STUB(devices)
STUB(devices_free)
STUB(discover_watcher_close)
STUB(discover_watcher_open)
STUB(discover_watcher_try_next)
STUB(free)
STUB(get_feature_report)
STUB(input_sink_disconnect)
STUB(input_sink_free)
STUB(input_sink_push)
STUB(open)
STUB(open_android_fd)
STUB(open_custom)
STUB(read_input_report)
STUB(send_feature_report)
STUB(watcher_close)
STUB(watcher_open)
STUB(watcher_try_read)
STUB(write_output_report)
''');
    final build = await Process.run('cc', [
      '-shared',
      '-fPIC',
      source.path,
      '-o',
      '${temporary.path}/liballblue_hid.so',
    ]);
    expect(build.exitCode, 0, reason: '${build.stderr}');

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
    final probe = File('${temporary.path}/probe.dart');
    await probe.writeAsString('''
import 'package:allblue_hid/src/ffi/hid_library_loader.dart';

void main() {
  if (AllblueHidNativeLibrary.instance.lastErrorMessage() != 'bundled HID fixture') {
    throw StateError('Expected the packaged liballblue_hid.so');
  }
}
''');
    final result = await Process.run(
      Platform.resolvedExecutable,
      ['--disable-dart-dev', '--packages=${config.path}', probe.path],
      workingDirectory: temporary.path,
      environment: {'ALLBLUE_LIB_DIR': '', 'LD_LIBRARY_PATH': temporary.path},
    );
    expect(result.exitCode, 0, reason: '${result.stdout}${result.stderr}');
  });
}
