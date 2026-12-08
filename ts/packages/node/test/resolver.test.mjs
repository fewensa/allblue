import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { createServer } from "node:http";
import { once } from "node:events";
import { mkdtemp, mkdir, writeFile, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import test from "node:test";
import * as tar from "tar";
import { resolveLibrary, OfflineCacheMissError, ChecksumMismatchError } from "../build/resolver.js";
import { unpack } from "../build/archive.js";

const sha = data => createHash("sha256").update(data).digest("hex");
const here = fileURLToPath(new URL("../build/resolver.js", import.meta.url));
async function fixture(t) {
  const temp = await mkdtemp(join(tmpdir(), "allblue-test-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  return temp;
}
test("explicit library directory has priority over source mode and offline cache", async t => {
  const temp = await fixture(t);
  const env = { ALLBLUE_LIB_DIR: temp, ALLBLUE_BUILD_FROM_SOURCE: "1", ALLBLUE_OFFLINE: "1" };
  await assert.rejects(resolveLibrary(env), /ALLBLUE_LIB_DIR/);
  const name = process.platform === "win32" ? "allblue.dll" : process.platform === "darwin" ? "liballblue.dylib" : "liballblue.so";
  await writeFile(join(temp, name), "override");
  assert.equal(await resolveLibrary(env), join(temp, name));
});

test("cold cache fails offline, an absent release pin fails before download", async t => {
  const cache = await fixture(t);
  const env = { ALLBLUE_CACHE_DIR: cache, ALLBLUE_MIRROR_URL: "http://127.0.0.1:9" };
  await assert.rejects(resolveLibrary({ ...env, ALLBLUE_OFFLINE: "1" }), OfflineCacheMissError);
  await assert.rejects(resolveLibrary(env, {}), /Missing release SHA-256/);
});

test("source mode reports an unavailable compiler without contacting the mirror", async t => {
  const temp = await fixture(t);
  await assert.rejects(resolveLibrary({ ALLBLUE_CACHE_DIR: temp, ALLBLUE_BUILD_FROM_SOURCE: "1",
    ALLBLUE_MIRROR_URL: "http://127.0.0.1:9", PATH: temp }), /Cargo/);
});

test("ZIP extraction rejects parent traversal and reads regular members", async t => {
  const dir = await fixture(t);
  const archive = join(dir, "test.zip");
  const writeZip = member => promisify(execFile)("python3", ["-c", [
    "import sys, zipfile",
    "with zipfile.ZipFile(sys.argv[1], 'w') as archive:",
    "    archive.writestr(sys.argv[2], b'payload')",
  ].join("\n"), archive, member]);
  await writeZip("bin/allblue.dll");
  await unpack(archive, dir, true);
  assert.equal(await readFile(join(dir, "bin/allblue.dll"), "utf8"), "payload");
  await writeZip("../outside.dll");
  await assert.rejects(unpack(archive, dir, true), /invalid relative path|unsafe/i);
});

test("16 processes share one verified download; tampering, retry and offline reuse", {
  skip: process.platform !== "linux",
}, async t => {
  const temp = await fixture(t);
  const src = join(temp, "src");
  const name = "liballblue.so";
  await mkdir(join(src, "lib"), { recursive: true });
  await writeFile(join(src, "lib", name), "fixture shared library");
  const archive = join(temp, "test.tar.gz");
  await tar.c({ cwd: src, file: archive, gzip: true }, ["lib"]);
  const payload = await readFile(archive);
  let reply = payload;
  let retry = false;
  const urls = [];
  const server = createServer((req, res) => {
    urls.push(req.url);
    if (retry) { retry = false; res.writeHead(503).end(); }
    else setTimeout(() => res.end(reply), 20);
  }).listen(0, "127.0.0.1");
  t.after(() => { server.closeAllConnections(); return new Promise(resolve => server.close(resolve)); });
  await once(server, "listening");
  const env = { ALLBLUE_CACHE_DIR: join(temp, "cache"),
    ALLBLUE_MIRROR_URL: "http://127.0.0.1:" + server.address().port + "/releases" };
  const target = { x64: "linux-x86_64-gnu", arm64: "linux-aarch64-gnu", arm: "linux-armv7-gnueabihf" }[process.arch];
  const asset = "allblue-v0.2.10-" + target + ".tar.gz";
  const pins = { [asset]: sha(payload) };
  reply = Buffer.from("invalid compressed bytes");
  await assert.rejects(resolveLibrary(env, pins), ChecksumMismatchError);
  assert.deepEqual(await readdir(join(env.ALLBLUE_CACHE_DIR, "staging")), []);
  assert.equal(urls.length, 1);
  reply = payload;
  const cli = 'const [mod,env,pins]=process.argv.slice(1); require(mod).resolveLibrary(JSON.parse(env),JSON.parse(pins)).then(console.log)';
  const runs = await Promise.all(Array.from({ length: 16 }, () => promisify(execFile)(process.execPath,
    ["-e", cli, here, JSON.stringify(env), JSON.stringify(pins)])));
  assert.equal(urls.length, 2);
  assert.equal(new Set(runs.map(r => r.stdout)).size, 1);
  const primary = runs[0].stdout.trim();
  assert.equal(basename(primary), name);
  assert.equal(await readFile(primary, "utf8"), "fixture shared library");
  const offline = { ...env, ALLBLUE_OFFLINE: "1" };
  assert.equal(await resolveLibrary(offline, pins), primary);
  await writeFile(primary, "corrupt");
  await assert.rejects(resolveLibrary(offline, pins), OfflineCacheMissError);
  assert.equal(urls.length, 2);
  retry = true;
  assert.equal(await resolveLibrary(env, pins), primary);
  assert.equal(urls.length, 4);
  assert.deepEqual(new Set(urls), new Set(["/releases/v0.2.10/" + asset]));
});
