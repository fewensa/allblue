import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createReadStream, createWriteStream } from "node:fs";
import { copyFile, mkdir, mkdtemp, open, readFile, rename, rm, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pipeline } from "node:stream/promises";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import { unpackHidArchive } from "./archive.js";
import { hidAddon } from "./binding.js";
import { nativeHashes } from "./native_hashes.js";

export class HidOfflineCacheMissError extends Error {}
export class HidChecksumMismatchError extends Error {}

const version: string = (require("../package.json") as { version: string }).version;
const mirror = "https://github.com/fewensa/allblue/releases/download";
const windows = process.platform === "win32";

function hostTarget(): string {
  const arch = { x64: "x86_64", ia32: "i686", arm64: "aarch64", arm: "armv7" }[
    process.arch as string
  ];
  if (windows && arch && arch !== "armv7") return "windows-" + arch;
  if (process.platform === "darwin" && (arch === "x86_64" || arch === "aarch64")) {
    return "macos-universal";
  }
  if (process.platform === "linux" && arch && arch !== "i686") {
    return "linux-" + arch + (arch === "armv7" ? "-gnueabihf" : "-gnu");
  }
  throw new Error(`Unsupported desktop target: ${process.platform}/${process.arch}`);
}

const releaseLibName = windows
  ? "allblue_hid.dll"
  : process.platform === "darwin"
    ? "liballblue_hid.dylib"
    : "liballblue_hid.so";
const archiveMember = join(windows ? "bin" : "lib", releaseLibName);
const legacyLibName = releaseLibName.replace(".", "_ffi.");

async function sha256File(path: string): Promise<string> {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) {
    hash.update(chunk);
  }
  return hash.digest("hex");
}

async function isRegularFile(path: string): Promise<boolean> {
  try {
    return (await stat(path)).isFile();
  } catch {
    return false;
  }
}

async function isVerifiedCache(dir: string): Promise<boolean> {
  try {
    const marker = (await readFile(join(dir, ".complete"), "ascii")).trim();
    return marker === (await sha256File(join(dir, archiveMember)));
  } catch {
    return false;
  }
}

async function withLock<T>(lockPath: string, operation: () => Promise<T>): Promise<T> {
  await mkdir(dirname(lockPath), { recursive: true });
  const file = await open(lockPath, "a+", 0o600);
  try {
    while (!hidAddon().lock(file.fd)) {
      await delay(25);
    }
    return await operation();
  } finally {
    await file.close();
  }
}

async function buildFromSource(
  cache: string,
  target: string,
  env: NodeJS.ProcessEnv,
): Promise<string> {
  return withLock(join(cache, ".hid-build.lock"), async () => {
    const root = resolve(__dirname, "../../../..");
    const outDir = resolve(env.CARGO_TARGET_DIR ?? join(root, "rust/target"));
    try {
      await promisify(execFile)(
        "cargo",
        [
          "build",
          "--manifest-path",
          join(root, "rust/Cargo.toml"),
          "-p",
          "allblue-hid-ffi",
          "--offline",
          "--profile",
          "release-ffi",
          "--target-dir",
          outDir,
        ],
        { env: { ...env, CARGO_BUILD_JOBS: "4" } },
      );
    } catch (error) {
      throw new Error("Source build needs Cargo, cached dependencies, and the ALLBlue checkout", {
        cause: error,
      });
    }
    const dest = join(cache, "from-source", "allblue-hid", version, target, releaseLibName);
    await mkdir(dirname(dest), { recursive: true });
    const temp = `${dest}.${randomUUID()}`;
    try {
      await copyFile(join(outDir, "release-ffi", releaseLibName), temp);
      await rename(temp, dest);
    } finally {
      await rm(temp, { force: true });
    }
    return dest;
  });
}

class HttpFailure extends Error {
  constructor(readonly status: number) {
    super(`HTTP ${status}`);
  }
}

async function downloadFile(url: string, destPath: string): Promise<void> {
  for (const pause of [0, 500, 1500]) {
    if (pause) await delay(pause);
    const cancel = new AbortController();
    let timer = setTimeout(() => cancel.abort(), 10000);
    try {
      const response = await fetch(url, { signal: cancel.signal });
      if (!response.ok || !response.body) throw new HttpFailure(response.status);
      const reader = response.body.getReader();
      async function* chunks() {
        for (;;) {
          clearTimeout(timer);
          timer = setTimeout(() => cancel.abort(), 60000);
          const next = await reader.read();
          if (next.done) return;
          yield next.value;
        }
      }
      await pipeline(chunks(), createWriteStream(destPath));
      return;
    } catch (error) {
      if ((error instanceof HttpFailure && error.status < 500) || pause === 1500) {
        throw error;
      }
    } finally {
      clearTimeout(timer);
      cancel.abort();
    }
  }
}

export async function resolveHidLibrary(
  env: NodeJS.ProcessEnv = process.env,
  pins: Readonly<Record<string, string>> = nativeHashes,
): Promise<string> {
  // Step 1: Explicit ALLBLUE_LIB_DIR override (dev / air-gapped / CI).
  if (env.ALLBLUE_LIB_DIR) {
    for (const candidate of [releaseLibName, legacyLibName]) {
      const full = resolve(env.ALLBLUE_LIB_DIR, candidate);
      if (await isRegularFile(full)) {
        return full;
      }
    }
    throw new Error(`Missing ${releaseLibName} (or ${legacyLibName}) in ALLBLUE_LIB_DIR`);
  }

  const target = hostTarget();
  const cache = resolve(
    env.ALLBLUE_CACHE_DIR ??
      (windows
        ? join(env.LOCALAPPDATA ?? homedir(), "allblue/cache")
        : join(homedir(), process.platform === "darwin" ? "Library/Caches/allblue" : ".cache/allblue")),
  );

  // Step 2: Explicit source build override.
  if (/^(1|true)$/i.test(env.ALLBLUE_BUILD_FROM_SOURCE ?? "")) {
    return buildFromSource(cache, target, env);
  }

  // Step 3: Verified local cache hit.
  const dest = join(cache, `v${version}`, "allblue-hid", target);
  const primary = join(dest, archiveMember);
  if (await isVerifiedCache(dest)) {
    return primary;
  }

  // Step 4: SHA-256 verified release download with atomic move.
  return withLock(join(cache, `v${version}-allblue-hid-${target}.lock`), async () => {
    if (await isVerifiedCache(dest)) {
      return primary;
    }
    if (env.ALLBLUE_OFFLINE === "1") {
      throw new HidOfflineCacheMissError(`No verified HID cache at ${dest}`);
    }
    const asset = `allblue-hid-v${version}-${target}${windows ? ".zip" : ".tar.gz"}`;
    const pin = pins[asset];
    if (!pin || !/^[a-f0-9]{64}$/.test(pin)) {
      throw new Error(`Missing release SHA-256 for ${asset}`);
    }
    const staging = join(cache, "staging");
    await mkdir(staging, { recursive: true });
    const temp = await mkdtemp(join(staging, "hid-download-"));
    try {
      const archivePath = join(temp, asset);
      const base = (env.ALLBLUE_MIRROR_URL ?? mirror).replace(/\/+$/, "");
      await downloadFile(`${base}/v${version}/${asset}`, archivePath);
      if ((await sha256File(archivePath)) !== pin) {
        throw new HidChecksumMismatchError(`Checksum mismatch for ${asset}`);
      }
      const extracted = join(temp, "extracted");
      await mkdir(extracted);
      await unpackHidArchive(archivePath, extracted, windows);
      const checksum = await sha256File(join(extracted, archiveMember));
      const marker = await open(join(extracted, ".complete"), "wx");
      try {
        await marker.writeFile(`${checksum}\n`);
        await marker.sync();
      } finally {
        await marker.close();
      }
      await mkdir(dirname(dest), { recursive: true });
      await rm(dest, { recursive: true, force: true });
      await rename(extracted, dest);
    } finally {
      await rm(temp, { recursive: true, force: true });
    }
    return primary;
  });
}
