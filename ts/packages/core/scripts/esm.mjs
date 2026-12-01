import { writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const require = createRequire(resolve("package.json"));
const names = Object.keys(require("./build/index.js"));
await writeFile("build/index.mjs", `import sdk from "./index.js";\nexport const { ${names.join(", ")} } = sdk;\n`);
await writeFile("build/index.d.mts", 'export * from "./index.js";\n');
