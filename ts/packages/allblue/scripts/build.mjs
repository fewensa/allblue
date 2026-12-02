import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const require = createRequire(resolve("package.json"));
const names = Object.keys(require("./build/index.js"));
writeFileSync(
  "build/index.mjs",
  `import sdk from "./index.js";\nexport const { ${names.join(", ")} } = sdk;\n`,
);
writeFileSync("build/index.d.mts", 'export * from "./index.js";\n');
mkdirSync("build/web", { recursive: true });
writeFileSync("build/web/package.json", '{"type":"module"}\n');
for (const ext of ["mjs", "d.mts"]) {
  writeFileSync(`build/net.${ext}`, 'export * from "@allbluex/net";\n');
  writeFileSync(`build/miniapp.${ext}`, 'export * from "@allbluex/miniapp";\n');
}
