import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { stageNativeLibraries } from '../dart/packages/allblue_flutter/ohos/native_libraries.ts';

const version = '0.2.11';
const abis = ['arm64-v8a', 'x86_64'];
const libraries = ['liballblue.so', 'liballblue_hid.so', 'liballblue_ohos_napi.so'];
const asset = (abi) => `allblue-v${version}-ohos-${abi}.tar.gz`;
const payload = (abi, library) => `${abi}/${library}\n`;

async function fixture(t) {
  const root = await mkdtemp(join(tmpdir(), 'allblue-ohos-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const moduleDir = join(root, 'module');
  const cache = join(root, 'cache');
  const env = {
    ...process.env,
    ALLBLUE_CACHE_DIR: cache,
    ALLBLUE_LIB_DIR: '',
    ALLBLUE_MIRROR_URL: '',
    ALLBLUE_OFFLINE: '1',
  };
  return { root, moduleDir, cache, env };
}

async function writeLibraries(directory, abi) {
  await mkdir(directory, { recursive: true });
  for (const library of libraries) {
    await writeFile(join(directory, library), payload(abi, library));
  }
}

async function checkLibraries(moduleDir) {
  for (const abi of abis) {
    for (const library of libraries) {
      assert.equal(await readFile(join(moduleDir, 'libs', abi, library), 'utf8'),
        payload(abi, library));
    }
  }
}

test('stages both local ABIs offline and rejects a partial override', async (t) => {
  const { root, moduleDir, env } = await fixture(t);
  env.ALLBLUE_LIB_DIR = join(root, 'local');
  for (const abi of abis) await writeLibraries(join(env.ALLBLUE_LIB_DIR, abi), abi);
  await stageNativeLibraries(moduleDir, version, {}, env);
  await checkLibraries(moduleDir);

  await writeFile(join(env.ALLBLUE_LIB_DIR, abis[0], libraries[0]), 'replacement');
  await rm(join(env.ALLBLUE_LIB_DIR, abis[1], libraries[2]));
  await assert.rejects(stageNativeLibraries(moduleDir, version, {}, env),
    /ALLBLUE_LIB_DIR is missing .*liballblue_ohos_napi\.so/);
  await checkLibraries(moduleDir);
});

test('fails closed without a valid pin or a verified offline archive', async (t) => {
  const { moduleDir, env } = await fixture(t);
  for (const pin of [undefined, 'not-a-hash', '0'.repeat(64)]) {
    await assert.rejects(stageNativeLibraries(moduleDir, version, { [asset(abis[0])]: pin }, env),
      /No pinned SHA-256/);
  }
  await assert.rejects(
    stageNativeLibraries(moduleDir, version, { [asset(abis[0])]: '1'.repeat(64) }, env),
    /No verified offline cache/,
  );
  assert.deepEqual(await readdir(join(moduleDir, 'libs')), []);
});

test('downloads pinned mirror archives, rechecks cached bytes and rejects mismatches', async (t) => {
  const { root, moduleDir, cache, env } = await fixture(t);
  const archives = new Map();
  const hashes = {};
  for (const abi of abis) {
    const name = asset(abi);
    const content = join(root, abi);
    await writeLibraries(join(content, 'lib'), abi);
    const file = join(root, name);
    execFileSync('tar', ['-czf', file, '-C', content, 'lib']);
    const bytes = await readFile(file);
    archives.set(`/mirror/v${version}/${name}`, bytes);
    hashes[name] = createHash('sha256').update(bytes).digest('hex');
  }

  const requests = [];
  const server = createServer((request, response) => {
    requests.push(request.url);
    const bytes = archives.get(request.url);
    response.writeHead(bytes ? 200 : 404).end(bytes);
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(() => new Promise((resolve) => server.close(resolve)));
  env.ALLBLUE_MIRROR_URL = `http://127.0.0.1:${server.address().port}/mirror///`;
  env.ALLBLUE_OFFLINE = '0';
  await stageNativeLibraries(moduleDir, version, hashes, env);
  await checkLibraries(moduleDir);
  assert.deepEqual(requests, [...archives.keys()]);

  env.ALLBLUE_OFFLINE = '1';
  await rm(join(moduleDir, 'libs'), { recursive: true });
  await stageNativeLibraries(moduleDir, version, hashes, env);
  await checkLibraries(moduleDir);
  const name = asset(abis[1]);
  const cached = join(cache, `v${version}`, 'ohos', hashes[name], name);
  await writeFile(cached, 'corrupt archive');
  await assert.rejects(stageNativeLibraries(moduleDir, version, hashes, env),
    /No verified offline cache/);
  assert.deepEqual(requests, [...archives.keys()]);

  env.ALLBLUE_OFFLINE = '0';
  archives.set(`/mirror/v${version}/${name}`, Buffer.from('wrong mirror bytes'));
  await assert.rejects(stageNativeLibraries(moduleDir, version, hashes, env),
    /SHA-256 mismatch/);
  assert.equal(await readFile(cached, 'utf8'), 'corrupt archive');
  await checkLibraries(moduleDir);
});
