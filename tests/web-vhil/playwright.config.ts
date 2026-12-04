import { existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { defineConfig } from "@playwright/test";

function detectCachedChromium(): string | undefined {
  if (process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH) {
    return process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH;
  }
  const cacheDir = join(homedir(), ".cache/ms-playwright");
  if (!existsSync(cacheDir)) return undefined;
  const dirs = readdirSync(cacheDir)
    .filter(name => name.startsWith("chromium-"))
    .sort()
    .reverse();
  for (const dir of dirs) {
    const candidate = join(cacheDir, dir, "chrome-linux64", "chrome");
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  return undefined;
}

const port = Number(process.env.VHIL_PORT ?? 41793);
const executablePath = detectCachedChromium();

export default defineConfig({
  testDir: ".",
  testMatch: process.env.ALLBLUE_DART_ACCESS ? "dart-access.playwright.ts" : "*.spec.ts",
  outputDir: "build/test-results",
  timeout: 30000,
  fullyParallel: false,
  workers: 1,
  reporter: "list",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    browserName: "chromium",
    headless: true,
    launchOptions: {
      ...(executablePath ? { executablePath } : {}),
      args: [
        "--headless=new",
        "--enable-experimental-web-platform-features",
        "--enable-features=WebBluetoothNewPermissionsBackend",
      ],
    },
  },
  webServer: {
    command: `VHIL_PORT=${port} node server.mjs`,
    url: `http://127.0.0.1:${port}/${process.env.ALLBLUE_DART_ACCESS ? "dart-access.js" : ""}`,
    reuseExistingServer: process.env.ALLBLUE_PUBLISHED_TEST !== "1",
    timeout: 15000,
  },
});
