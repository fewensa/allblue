import 'dart:io';

import 'package:test/test.dart';

void main() {
  test('Flutter package manifests use only bundled native sources', () {
    final core = Directory.current;
    final packages = core.parent.listSync().whereType<Directory>().where(
        (dir) =>
            File.fromUri(dir.uri.resolve('pubspec.yaml')).existsSync() &&
            dir.uri.pathSegments
                .where((part) => part.startsWith('allblue'))
                .isNotEmpty);
    final owners = <String, Uri>{};
    for (final package in packages) {
      final android = Directory.fromUri(package.uri.resolve('android/'));
      if (android.existsSync()) {
        final gradle = File.fromUri(android.uri.resolve('build.gradle'))
            .readAsStringSync();
        expect(gradle, isNot(contains(List.filled(4, '../').join())));
        for (final file in android
            .listSync(recursive: true)
            .whereType<File>()
            .where((file) => file.path.endsWith('.java'))) {
          final relative = file.uri.path.split('/src/main/java/').last;
          expect(owners[relative], isNull,
              reason: 'Duplicate Java class: $relative');
          owners[relative] = package.uri;
        }
      }
      final darwin = Directory.fromUri(package.uri.resolve('darwin/'));
      if (darwin.existsSync()) {
        for (final file in darwin.listSync().whereType<File>().where((f) =>
            f.path.endsWith('.podspec') || f.path.endsWith('Package.swift'))) {
          expect(file.readAsStringSync(),
              isNot(contains('Frameworks/' 'ALLBlue.xcframework')));
        }
      }
    }
    final companion =
        Directory.fromUri(core.parent.uri.resolve('allblue_flutter/'));
    if (companion.existsSync()) {
      expect(
          owners['io/allblue/android/ALLBlueAndroidHost.java'], companion.uri);
      expect(owners['io/allblue/flutter/ALLBlueFlutterPlugin.java'],
          companion.uri);
    }
  });
}
