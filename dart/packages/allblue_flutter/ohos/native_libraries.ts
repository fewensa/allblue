import { execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  closeSync, copyFileSync, createReadStream, existsSync, mkdirSync,
  mkdtempSync, openSync, renameSync, rmSync, statSync,
} from 'node:fs';
import { homedir, platform } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';

const abis = ['arm64-v8a', 'x86_64'];
const libraries = ['liballblue.so', 'liballblue_hid.so', 'liballblue_ohos_napi.so'];
const releaseUrl = 'https://github.com/fewensa/allblue/releases/download';
const run = promisify(execFile);

function cacheDirectory(env: NodeJS.ProcessEnv): string {
  const override = env.ALLBLUE_CACHE_DIR?.trim();
  if (override) return override;
  if (platform() === 'darwin') return join(homedir(), 'Library', 'Caches', 'allblue');
  if (platform() === 'win32') {
    return join(env.LOCALAPPDATA || homedir(), 'allblue', 'cache');
  }
  return join(homedir(), '.cache', 'allblue');
}

async function sha256(file: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

async function releaseArchive(
  abi: string,
  version: string,
  hashes: Readonly<Record<string, string>>,
  env: NodeJS.ProcessEnv,
): Promise<string> {
  const asset = `allblue-v${version}-ohos-${abi}.tar.gz`;
  const expected = hashes[asset];
  if (!expected || !/^[0-9a-f]{64}$/.test(expected) || /^0+$/.test(expected)) {
    throw new Error(`No pinned SHA-256 for ${asset}. Set ALLBLUE_LIB_DIR for a local OHOS build.`);
  }

  const cache = join(cacheDirectory(env), `v${version}`, 'ohos', expected);
  const archive = join(cache, asset);
  if (existsSync(archive) && await sha256(archive) === expected) return archive;
  if (env.ALLBLUE_OFFLINE?.trim() === '1') {
    throw new Error(`No verified offline cache for ${asset} at ${archive}`);
  }

  const mirror = (env.ALLBLUE_MIRROR_URL?.trim() || releaseUrl).replace(/\/+$/, '');
  mkdirSync(cache, { recursive: true });
  const transfer = mkdtempSync(join(cache, '.download-'));
  const download = join(transfer, asset);
  try {
    await run('curl', [
      '--disable', '--fail', '--silent', '--show-error', '--location',
      '--proto', '=https,http', '--proto-redir', '=https,http',
      '--connect-timeout', '10', '--max-time', '60', '--retry', '2',
      '--output', download, '--', `${mirror}/v${version}/${asset}`,
    ], { env });
    const actual = await sha256(download);
    if (actual !== expected) {
      throw new Error(`SHA-256 mismatch for ${asset}: expected ${expected}, got ${actual}`);
    }
    renameSync(download, archive);
    return archive;
  } finally {
    rmSync(transfer, { recursive: true, force: true });
  }
}

function extractLibrary(archive: string, library: string, output: string): void {
  const file = openSync(output, 'wx');
  try {
    // Stream only the named member. Archive paths and links never touch disk.
    execFileSync('tar', ['-xOzf', archive, '--', `lib/${library}`], {
      stdio: ['ignore', file, 'pipe'],
    });
  } finally {
    closeSync(file);
  }
}

export async function stageNativeLibraries(
  moduleDir: string,
  version: string,
  hashes: Readonly<Record<string, string>>,
  env: NodeJS.ProcessEnv = process.env,
): Promise<void> {
  if (!/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error(`Invalid ALLBlue version: ${version}`);
  }
  const override = env.ALLBLUE_LIB_DIR?.trim();
  const destination = join(moduleDir, 'libs');
  mkdirSync(destination, { recursive: true });
  const staging = mkdtempSync(join(destination, '.allblue-'));
  try {
    for (const abi of abis) {
      const directory = join(staging, abi);
      mkdirSync(directory);
      const archive = override ? null : await releaseArchive(abi, version, hashes, env);
      for (const library of libraries) {
        const output = join(directory, library);
        if (archive) {
          extractLibrary(archive, library, output);
        } else {
          const local = join(override!, abi, library);
          if (!existsSync(local) || !statSync(local).isFile()) {
            throw new Error(`ALLBLUE_LIB_DIR is missing ${local}`);
          }
          copyFileSync(local, output);
        }
        if (statSync(output).size === 0) throw new Error(`Empty library for ${abi}: ${library}`);
      }
    }
    for (const abi of abis) {
      mkdirSync(join(destination, abi), { recursive: true });
      for (const library of libraries) {
        renameSync(join(staging, abi, library), join(destination, abi, library));
      }
    }
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}
