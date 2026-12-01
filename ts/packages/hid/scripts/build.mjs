import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

function run(args) {
  const result = spawnSync("cmake", args, { stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

// Emit ESM wrapper for Node entrypoint and module marker for WebHID ESM build.
const require = createRequire(resolve("package.json"));
const names = Object.keys(require("./build/index.js"));
writeFileSync(
  "build/index.mjs",
  `import sdk from "./index.js";\nexport const { ${names.join(", ")} } = sdk;\n`,
);
writeFileSync("build/index.d.mts", 'export * from "./index.js";\n');
mkdirSync("build/web", { recursive: true });
writeFileSync("build/web/package.json", '{"type":"module"}\n');

// Derive dynamic dispatch table directly from c/include/allblue/allblue_hid.h.
const include = resolve("../../../c/include");
const header = readFileSync(join(include, "allblue/allblue_hid.h"), "utf8");
const symbols = [...header.matchAll(/^([\w *]+?)\b(allblue_hid_\w+)\(([^;]*)\);/gm)].filter(
  ([line]) => !line.trimStart().startsWith("typedef"),
);

mkdirSync("build/native", { recursive: true });
writeFileSync(
  "build/native/api.h",
  "typedef struct {\n" +
    symbols.map(([, result, name, args]) => `  ${result} (*${name})(${args});`).join("\n") +
    "\n} HidSymbols;\n",
);
writeFileSync(
  "build/native/symbols.inc",
  symbols.map(([, , name]) => `LOAD(${name})`).join("\n") + "\n",
);

run([
  "-S",
  ".",
  "-B",
  "build/native",
  "-DCMAKE_BUILD_TYPE=Release",
  "-DALLBLUE_INCLUDE=" + include,
  "-DNODE_INCLUDE=" +
    (process.env.NODE_INCLUDE_DIR ?? resolve(dirname(process.execPath), "../include/node")),
]);
run(["--build", "build/native", "--config", "Release"]);
