import { copyFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";

const here = dirname(fileURLToPath(import.meta.url));
const published = process.argv.includes("--published");
const repoRoot = resolve(here, "../..");
const outDir = resolve(here, "build");
mkdirSync(outDir, { recursive: true });

await esbuild.build({
  entryPoints: [resolve(here, "harness-entry.ts")],
  outfile: resolve(outDir, "bundle.js"),
  bundle: true,
  format: "esm",
  platform: "browser",
  target: ["es2022"],
  conditions: ["browser", "import", "default"],
  nodePaths: published ? [] : [resolve(repoRoot, "ts/node_modules")],
  alias: published ? {} : {
    allbluex: resolve(repoRoot, "ts/packages/allblue/build/web/index.web.js"),
    "@allbluex/web": resolve(repoRoot, "ts/packages/web/build/esm/index.js"),
    "@allbluex/core": resolve(repoRoot, "ts/packages/core/build/index.js"),
    "@allbluex/hid": resolve(repoRoot, "ts/packages/hid/build/web/index.web.js"),
  },
});

const wasmCandidates = published ? [fileURLToPath(import.meta.resolve("@allbluex/web/allblue_wasm.wasm"))] : [
  resolve(repoRoot, "ts/packages/web/build/allblue_wasm.wasm"),
  resolve(repoRoot, "rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm"),
  resolve(repoRoot, "rust/target/wasm32-unknown-unknown/release/allblue_wasm.wasm"),
];
const wasmPath = wasmCandidates.find(path => existsSync(path));
if (!wasmPath) {
  throw new Error(
    "Missing allblue_wasm.wasm. Build rust/crates/allblue-wasm with --target wasm32-unknown-unknown --profile release-ffi first.",
  );
}
copyFileSync(wasmPath, resolve(outDir, "allblue_wasm.wasm"));

writeFileSync(
  resolve(outDir, "index.html"),
  `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>ALLBlue Web vHIL Harness</title></head>
<body>
<button id="gesture">User Gesture</button>
<script type="module">
  import * as harness from "/bundle.js";
  harness.configureWasm("/allblue_wasm.wasm");
  window.__ALLBLUE_VHIL__ = harness;
  window.__ALLBLUE_READY__ = true;
</script>
</body>
</html>
`,
);
