const { existsSync } = require("node:fs");
const { join } = require("node:path");

// A source workspace installs its compiler before it can build this package.
if (!existsSync(join(__dirname, "../src/node_hid_device.ts"))) {
  require("../build/resolver.js").resolveHidLibrary().catch(error => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
