import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

function run(args) {
  const result = spawnSync("cmake", args, { stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const include = resolve("../../../c/include");
const header = readFileSync(join(include, "allblue/allblue.h"), "utf8");
const symbols = [...header.matchAll(/^([\w *]+?)\b(allblue_\w+)\(([^;]*)\);/gm)];
// Derive the dynamic dispatch table from the same declarations as the FFI.
mkdirSync("build/native", { recursive: true });
writeFileSync("build/native/api.h", "typedef struct {\n" + symbols.map(
  ([, result, name, args]) => `  ${result} (*${name})(${args});`,
).join("\n") + "\n} Api;\n");
writeFileSync("build/native/symbols.inc", symbols.map(([, , name]) => `LOAD(${name})`).join("\n"));
run(["-S", ".", "-B", "build/native", "-DCMAKE_BUILD_TYPE=Release",
  "-DALLBLUE_INCLUDE=" + include,
  "-DNODE_INCLUDE=" + (process.env.NODE_INCLUDE_DIR ?? resolve(dirname(process.execPath), "../include/node"))]);
run(["--build", "build/native", "--config", "Release"]);
