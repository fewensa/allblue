import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { buildNative, writeHashModule } from "../../../scripts/native-build.mjs";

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

writeHashModule();
buildNative("hid");
