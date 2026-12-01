const { existsSync } = require("node:fs");
const { join } = require("node:path");

// A source workspace installs its compiler before it can build this package.
if (!existsSync(join(__dirname, "../src/entry.ts"))) {
  require("../build/resolver.js").resolveLibrary().catch(error => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
