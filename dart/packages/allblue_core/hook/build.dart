import 'dart:io';

import 'package:allblue_core/src/hook/resolver.dart';
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';
import 'package:native_toolchain_c/native_toolchain_c.dart';
import 'package:path/path.dart' as p;

Future<void> main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) {
      return;
    }

    // Some supported code_assets versions cannot decode an OS named "ohos".
    // Let hvigor stage the libraries even when the SDK sends an explicit target.
    if (input.config.json
        case {
          'extensions': {'code_assets': {'target_os': 'ohos'}},
        }) {
      return;
    }

    final codeConfig = input.config.code;
    final mergedEnv = <String, String>{...Platform.environment};
    for (final key in const <String>[
      'ALLBLUE_LIB_DIR',
      'ALLBLUE_BUILD_FROM_SOURCE',
      'ALLBLUE_OFFLINE',
      'ALLBLUE_MIRROR_URL',
      'ALLBLUE_CACHE_DIR',
      'ALLBLUE_NATIVE_PROFILE',
      'ALLBLUE_TARGET_OS',
      'OHOS_NDK_HOME',
    ]) {
      final defined = input.userDefines[key];
      if (defined != null && defined.toString().isNotEmpty) {
        mergedEnv[key] = defined.toString();
      }
    }
    final targetOS = codeConfig.targetOS;
    if (targetOS == OS.linux &&
        _usesOhosToolchain(codeConfig.cCompiler?.compiler, mergedEnv)) {
      // Flutter OHOS can report Linux while using DevEco clang. Its hvigor
      // task stages liballblue.so with the Dart callbacks already built in.
      return;
    }

    final target = NativeTargetSpec.forTarget(
      targetOS,
      codeConfig.targetArchitecture,
      iosSdk: targetOS == OS.iOS ? codeConfig.iOS.targetSdk : null,
    );
    if (target == null) {
      return;
    }

    final dartBin = File(Platform.resolvedExecutable).parent;
    await CBuilder.library(
      name: 'allblue_packet_port',
      assetName: 'packet_port',
      sources: ['src/packet_port.c', 'src/net_port.c'],
      includes: [dartBin.parent.uri.resolve('include/').toFilePath()],
    ).run(input: input, output: output);

    final resolver = NativeBinaryResolver(environment: mergedEnv);

    try {
      final resolved = await resolver.resolve(
        target: target,
        packageRoot: input.packageRoot,
      );
      var library = resolved.file;
      if (resolved.linkMode is StaticLinking) {
        // Flutter embeds dynamic code assets. Link just this architecture of
        // the verified static framework with its platform dependencies.
        final sdk = target.appleSdk!;
        final arch = codeConfig.targetArchitecture == Architecture.arm64
            ? 'arm64'
            : 'x86_64';
        final triple = switch (sdk) {
          'macosx' => '$arch-apple-macos10.15',
          'iphoneos' => '$arch-apple-ios13.0',
          _ => '$arch-apple-ios13.0-simulator',
        };
        final dylib = File.fromUri(
          input.outputDirectory.resolve(target.libraryFileName),
        );
        await dylib.parent.create(recursive: true);
        final result = await Process.run('xcrun', [
          '--sdk',
          sdk,
          'clang',
          '-target',
          triple,
          '-dynamiclib',
          '-Xlinker',
          '-force_load',
          '-Xlinker',
          library!.path,
          '-install_name',
          '@rpath/${target.libraryFileName}',
          '-framework',
          'Foundation',
          '-framework',
          'CoreFoundation',
          '-lobjc',
          '-framework',
          'CoreBluetooth',
          '-framework',
          'Security',
          if (sdk == 'macosx') ...[
            '-framework',
            'IOBluetooth',
            '-framework',
            'CoreWLAN',
          ] else ...[
            '-framework',
            'NetworkExtension',
            '-framework',
            'SystemConfiguration',
          ],
          '-framework',
          'ExternalAccessory',
          if (sdk == 'macosx') ...['-framework', 'IOKit'],
          '-o',
          dylib.path,
        ]);
        if (result.exitCode != 0) {
          throw StateError('Apple native asset link failed: ${result.stderr}');
        }
        library = dylib;
      }
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: kAllblueAssetName,
          linkMode: DynamicLoadingBundled(),
          file: library?.uri,
        ),
      );
    } on MissingHashPinException {
      if (resolver.nativeProfile != 'full') rethrow;
      // In an unreleased workspace checkout, Dart's semi-hermetic hook runner
      // strips custom ALLBLUE_* environment variables from hook/build.dart.
      // Fall back to a locally built workspace library when present; otherwise
      // defer to runtime ALLBLUE_LIB_DIR lookup in library_loader.dart.
      final devLib = resolver.findWorkspaceDevLibrary(
        target: target,
        packageRoot: input.packageRoot,
      );
      if (devLib != null) {
        output.assets.code.add(
          CodeAsset(
            package: input.packageName,
            name: kAllblueAssetName,
            linkMode: DynamicLoadingBundled(),
            file: devLib.uri,
          ),
        );
      }
    }
  });
}

bool _usesOhosToolchain(Uri? compiler, Map<String, String> environment) {
  if (environment['ALLBLUE_TARGET_OS']?.trim().toLowerCase() == 'ohos') {
    return true;
  }
  if (compiler == null) {
    return false;
  }
  final marker =
      RegExp(r'(^|[-_])(ohos|openharmony)($|[-_.])', caseSensitive: false);
  if (compiler.pathSegments.any(marker.hasMatch)) {
    return true;
  }
  final ndk = environment['OHOS_NDK_HOME']?.trim();
  if (ndk != null &&
      ndk.isNotEmpty &&
      p.isWithin(p.absolute(ndk), compiler.toFilePath())) {
    return true;
  }
  final sysroot = compiler.resolve('../../sysroot/usr/lib/');
  return ['aarch64-linux-ohos', 'x86_64-linux-ohos'].any(
    (triple) => Directory.fromUri(sysroot.resolve('$triple/')).existsSync(),
  );
}
