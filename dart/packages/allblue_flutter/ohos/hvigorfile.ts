import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { HvigorPlugin } from '@ohos/hvigor';
import { harTasks } from '@ohos/hvigor-ohos-plugin';
import { stageNativeLibraries } from './native_libraries';
import { nativeHashes } from './native_hashes';

const allblueNativeLibraries: HvigorPlugin = {
  pluginId: 'allblue-native-libraries',
  apply(node) {
    const moduleDir = node.getNodePath();
    node.registerTask({
      name: 'StageAllblueNativeLibraries',
      postDependencies: ['default@ProcessLibs'],
      async run() {
        const { version } = JSON.parse(readFileSync(join(moduleDir, 'oh-package.json5'), 'utf8'));
        await stageNativeLibraries(moduleDir, version, nativeHashes);
      },
    });
  },
};

export default {
  system: harTasks,
  plugins: [allblueNativeLibraries],
};
