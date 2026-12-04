import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

// Both source builds and release cross-builds derive the symbol list from the C ABI.
export function buildNative(pkg, directory = "build/native", options = []) {
  const include = resolve("../../../c/include");
  const hid = pkg === "hid";
  const stem = hid ? "allblue_hid" : "allblue";
  const header = readFileSync(join(include, "allblue", stem + ".h"), "utf8");
  // Native Objective-C handles are outside the portable Node API, including when cross-building.
  const portable = header.replace(/^#(?:ifdef __APPLE__|if defined\(__APPLE__\))$[\s\S]*?^#endif\b[^\n]*/gm, "");
  const symbols = [...portable.matchAll(/^([\w *]+?)\b(allblue_\w+)\(([^;]*)\);/gm)]
    .filter(([line, , name]) => name.startsWith(stem + "_") && !line.trimStart().startsWith("typedef"));
  mkdirSync(directory, { recursive: true });
  const fields = symbols.map(([, result, name, args]) => `  ${result} (*${name})(${args});`);
  writeFileSync(join(directory, "api.h"), `typedef struct {\n${fields.join("\n")}\n} ${hid ? "HidSymbols" : "Api"};\n`);
  writeFileSync(join(directory, "symbols.inc"), symbols.map(([, , name]) => `LOAD(${name})\n`).join(""));
  const nodeInclude = process.env.NODE_INCLUDE_DIR ?? resolve(dirname(process.execPath), "../include/node");
  execFileSync("cmake", ["-S", ".", "-B", directory, "-DCMAKE_BUILD_TYPE=Release",
    "-DALLBLUE_INCLUDE=" + include, "-DNODE_INCLUDE=" + nodeInclude, ...options], { stdio: "inherit" });
  execFileSync("cmake", ["--build", directory, "--config", "Release", "--parallel", process.env.CMAKE_BUILD_PARALLEL_LEVEL || "4"], { stdio: "inherit" });
}

export function writeHashModule() {
  const require = createRequire(resolve("package.json"));
  const { nativeHashes } = require("./build/native_hashes.js");
  writeFileSync("build/native_hashes.mjs", `export const nativeHashes = ${JSON.stringify(nativeHashes, null, 2)};\n`);
}
