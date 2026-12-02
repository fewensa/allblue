import 'dart:io';

import 'package:allblue_core/src/hook/resolver.dart';
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

void main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) {
      return;
    }

    final codeConfig = input.config.code;
    final target = NativeTargetSpec.forTarget(
      codeConfig.targetOS,
      codeConfig.targetArchitecture,
    );
    if (target == null) {
      return;
    }

    final mergedEnv = <String, String>{...Platform.environment};
    for (final key in const <String>[
      'ALLBLUE_LIB_DIR',
      'ALLBLUE_BUILD_FROM_SOURCE',
      'ALLBLUE_OFFLINE',
      'ALLBLUE_MIRROR_URL',
      'ALLBLUE_CACHE_DIR',
    ]) {
      final defined = input.userDefines[key];
      if (defined != null && defined.toString().isNotEmpty) {
        mergedEnv[key] = defined.toString();
      }
    }

    final resolver = NativeBinaryResolver(environment: mergedEnv);

    try {
      final resolved = await resolver.resolve(
        target: target,
        packageRoot: input.packageRoot,
      );
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: kAllblueAssetName,
          linkMode: resolved.linkMode,
          file: resolved.file?.uri,
        ),
      );
    } on MissingHashPinException {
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
