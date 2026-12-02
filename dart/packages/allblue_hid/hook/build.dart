import 'dart:io';

import 'package:allblue_hid/src/hook/resolver.dart';
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

void main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) {
      return;
    }

    final codeConfig = input.config.code;
    final target = HidNativeTargetSpec.forTarget(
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

    final resolver = HidNativeBinaryResolver(environment: mergedEnv);

    try {
      final resolved = await resolver.resolve(
        target: target,
        packageRoot: input.packageRoot,
      );
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: kAllblueHidAssetName,
          linkMode: resolved.linkMode,
          file: resolved.file?.uri,
        ),
      );
    } on HidMissingHashPinException {
      final devLib = resolver.findWorkspaceDevLibrary(
        target: target,
        packageRoot: input.packageRoot,
      );
      if (devLib != null) {
        output.assets.code.add(
          CodeAsset(
            package: input.packageName,
            name: kAllblueHidAssetName,
            linkMode: DynamicLoadingBundled(),
            file: devLib.uri,
          ),
        );
      }
    }
  });
}
