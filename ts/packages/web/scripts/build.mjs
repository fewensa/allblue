import { copyFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

mkdirSync("build/cjs", { recursive: true });
mkdirSync("build/esm", { recursive: true });
writeFileSync("build/cjs/package.json", '{"type":"commonjs"}\n');
writeFileSync("build/esm/package.json", '{"type":"module"}\n');

const wasmCandidates = [
  resolve("../../../rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm"),
  resolve("../../../rust/target/wasm32-unknown-unknown/release/allblue_wasm.wasm"),
];
const wasmPath = wasmCandidates.find(path => existsSync(path));
if (wasmPath) {
  copyFileSync(wasmPath, resolve("build/allblue_wasm.wasm"));
}
