import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFile, mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

for (const [pkg, addon, open] of [
  ["node", "allblue_node.node", "openCustomLoopback"],
  ["hid", "allblue_hid_node.node", "openCustomHidLoopback"],
]) {
  test(`${pkg} loads the platform prebuild before the local addon in CommonJS and ESM`, async t => {
    const source = fileURLToPath(new URL(`../packages/${pkg}/`, import.meta.url));
    // Keep the copied package beneath its workspace dependencies.
    const fixture = await mkdtemp(join(source, "test-package-"));
    t.after(() => rm(fixture, { recursive: true, force: true }));
    await copyFile(join(source, "package.json"), join(fixture, "package.json"));
    const build = join(fixture, "build");
    await mkdir(build);
    for (const name of await readdir(join(source, "build"))) {
      if (/\.(m?js|node)$/.test(name)) await copyFile(join(source, "build", name), join(build, name));
    }
    const prebuilds = join(fixture, "prebuilds", `${process.platform}-${process.arch}`);
    await mkdir(prebuilds, { recursive: true });
    const local = join(build, addon);
    const prebuilt = join(prebuilds, addon);
    await copyFile(local, prebuilt);
    for (const expected of [prebuilt, local]) {
      for (const esm of [false, true]) {
        const name = JSON.stringify(`@allbluex/${pkg}`);
        const entry = esm
          ? `import { createRequire } from "node:module"; const require = createRequire(import.meta.url); import * as sdk from ${name};`
          : `const sdk = require(${name});`;
        const code = `${entry}
          (async () => {
            const device = await sdk.${open}();
            await device.close();
            console.log(Object.keys(require.cache).filter(path => path.endsWith(".node")).join("\\n"));
          })();`;
        const loaded = execFileSync(process.execPath, ["--input-type", esm ? "module" : "commonjs", "-e", code],
          { cwd: fixture, encoding: "utf8" });
        assert.equal(loaded.trim(), expected);
      }
      if (expected === prebuilt) await rm(prebuilt);
    }
  });
}
