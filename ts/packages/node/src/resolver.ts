import { createHash, randomUUID } from "node:crypto";
import { createReadStream, createWriteStream, readFileSync, statSync } from "node:fs";
import { copyFile, mkdir, mkdtemp, open, readFile, rename, rm, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pipeline } from "node:stream/promises";
import { setTimeout as delay } from "node:timers/promises";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { addon } from "./binding.js";
import { unpack } from "./archive.js";
import { nativeHashes } from "./native_hashes.js";

export class OfflineCacheMissError extends Error {}
export class ChecksumMismatchError extends Error {}
const version: string = require("../package.json").version;
const mirror = "https://github.com/fewensa/allblue/releases/download";
const windows = process.platform === "win32";
function host() {
  const arch = { x64: "x86_64", ia32: "i686", arm64: "aarch64", arm: "armv7" }[process.arch as string];
  if (windows && arch && arch !== "armv7") return "windows-" + arch;
  if (process.platform === "darwin" && (arch === "x86_64" || arch === "aarch64")) return "macos-universal";
  if (process.platform === "linux" && arch && arch !== "i686")
    return "linux-" + arch + (arch === "armv7" ? "-gnueabihf" : "-gnu");
  throw new Error("Unsupported desktop target: " + process.platform + "/" + process.arch);
}
const name = windows ? "allblue.dll" : process.platform === "darwin" ? "liballblue.dylib" : "liballblue.so";
const member = join(windows ? "bin" : "lib", name);
const legacyLibName = name.replace(".", "_ffi.");
async function digest(path: string) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
}
async function regular(path: string) {
  try { return (await stat(path)).isFile(); } catch { return false; }
}
async function verified(dir: string) {
  try { return (await readFile(join(dir, ".complete"), "ascii")).trim() === await digest(join(dir, member)); }
  catch { return false; }
}
async function locked<T>(path: string, operation: () => Promise<T>) {
  await mkdir(dirname(path), { recursive: true });
  const file = await open(path, "a+", 0o600);
  try {
    while (!addon().lock(file.fd)) await delay(25);
    return await operation();
  } finally { await file.close(); }
}
async function build(cache: string, target: string, env: NodeJS.ProcessEnv) {
  return locked(join(cache, ".lock"), async () => {
    const root = resolve(__dirname, "../../../..");
    const out = resolve(env.CARGO_TARGET_DIR ?? join(root, "rust/target"));
    try {
      await promisify(execFile)("cargo", ["build", "--manifest-path", join(root, "rust/Cargo.toml"),
        "-p", "allblue-ffi", "--offline", "--profile", "release-ffi", "--target-dir", out],
      { env: { ...env, CARGO_BUILD_JOBS: "4" } });
    } catch (error) { throw new Error("Source build needs Cargo, cached dependencies and the ALLBlue checkout", { cause: error }); }
    const dest = join(cache, "from-source", version, target, name);
    await mkdir(dirname(dest), { recursive: true });
    const temp = dest + "." + randomUUID();
    try { await copyFile(join(out, "release-ffi", name), temp); await rename(temp, dest); }
    finally { await rm(temp, { force: true }); }
    return dest;
  });
}
class HttpFailure extends Error { constructor(readonly status: number) { super("HTTP " + status); } }
async function download(url: string, path: string) {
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
      await pipeline(chunks(), createWriteStream(path));
      return;
    } catch (error) {
      if ((error instanceof HttpFailure && error.status < 500) || pause === 1500) throw error;
    } finally { clearTimeout(timer); cancel.abort(); }
  }
}
function cacheRoot(env: NodeJS.ProcessEnv) {
  return resolve(env.ALLBLUE_CACHE_DIR ?? (windows ? join(env.LOCALAPPDATA ?? homedir(), "allblue/cache")
    : join(homedir(), process.platform === "darwin" ? "Library/Caches/allblue" : ".cache/allblue")));
}

function cachePackage(cache: string, target: string) {
  return join(cache, "v" + version, "allblue", target);
}

/** Resolve an override or verified cache without downloading or building. */
export function resolveLocalLibrary(env: NodeJS.ProcessEnv = process.env): string | undefined {
  if (env.ALLBLUE_LIB_DIR) {
    for (const file of [name, legacyLibName]) {
      const path = resolve(env.ALLBLUE_LIB_DIR, file);
      if (statSync(path, { throwIfNoEntry: false })?.isFile()) return path;
    }
    return undefined;
  }
  if (/^(1|true)$/i.test(env.ALLBLUE_BUILD_FROM_SOURCE ?? "")) return undefined;
  const dir = cachePackage(cacheRoot(env), host());
  const path = join(dir, member);
  try {
    const expected = readFileSync(join(dir, ".complete"), "ascii").trim();
    if (createHash("sha256").update(readFileSync(path)).digest("hex") === expected) return path;
  } catch { /* The async resolver can populate a cache miss. */ }
  return undefined;
}

export async function resolveLibrary(env: NodeJS.ProcessEnv = process.env,
  pins: Readonly<Record<string, string>> = nativeHashes): Promise<string> {
  if (env.ALLBLUE_LIB_DIR) {
    for (const file of [name, legacyLibName]) {
      const path = resolve(env.ALLBLUE_LIB_DIR, file);
      if (await regular(path)) return path;
    }
    throw new Error("Missing " + name + " in ALLBLUE_LIB_DIR");
  }
  const target = host();
  const cache = cacheRoot(env);
  if (/^(1|true)$/i.test(env.ALLBLUE_BUILD_FROM_SOURCE ?? "")) return build(cache, target, env);
  const dest = cachePackage(cache, target);
  const primary = join(dest, member);
  if (await verified(dest)) return primary;
  return locked(join(cache, `v${version}-allblue-${target}.lock`), async () => {
    if (await verified(dest)) return primary;
    if (env.ALLBLUE_OFFLINE === "1") throw new OfflineCacheMissError("No verified cache at " + dest);
    const asset = `allblue-v${version}-${target}` + (windows ? ".zip" : ".tar.gz");
    const pin = pins[asset];
    if (!pin || !/^[a-f0-9]{64}$/.test(pin)) throw new Error("Missing release SHA-256 for " + asset);
    const staging = join(cache, "staging");
    await mkdir(staging, { recursive: true });
    const temp = await mkdtemp(join(staging, "download-"));
    try {
      const archive = join(temp, asset);
      await download((env.ALLBLUE_MIRROR_URL ?? mirror).replace(/\/+$/, "") + "/v" + version + "/" + asset, archive);
      if (await digest(archive) !== pin) throw new ChecksumMismatchError("Checksum mismatch for " + asset);
      const extracted = join(temp, "extracted");
      await mkdir(extracted);
      await unpack(archive, extracted, windows);
      const checksum = await digest(join(extracted, member));
      const marker = await open(join(extracted, ".complete"), "wx");
      try { await marker.writeFile(checksum + "\n"); await marker.sync(); } finally { await marker.close(); }
      await mkdir(dirname(dest), { recursive: true });
      await rm(dest, { recursive: true, force: true });
      await rename(extracted, dest);
    } finally { await rm(temp, { recursive: true, force: true }); }
    return primary;
  });
}
