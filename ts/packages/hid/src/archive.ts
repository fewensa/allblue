import { createWriteStream } from "node:fs";
import { mkdir } from "node:fs/promises";
import { dirname, join, posix } from "node:path";
import { pipeline } from "node:stream/promises";
import * as tar from "tar";
import * as zip from "yauzl";

function safeName(path: string): string {
  if (path.startsWith("/") || /[\\:\x00-\x1f]/.test(path)) {
    throw new Error("Unsafe archive path");
  }
  const parts = path.split("/").filter(p => p !== "." && p !== "");
  if (
    parts.some(
      p =>
        p === ".." ||
        /[. ]$/.test(p) ||
        /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(p),
    ) ||
    parts[0]?.toLowerCase() === ".complete"
  ) {
    throw new Error("Unsafe archive component");
  }
  return parts.join("/");
}

class ArchiveEntries {
  private readonly entries = new Map<string, "file" | "directory" | "link">();

  add(path: string, type: "file" | "directory" | "link"): void {
    const name = safeName(path).toLowerCase();
    if (!name && type === "directory") return;
    if (!name || this.entries.has(name)) {
      throw new Error("Duplicate or empty archive entry");
    }
    this.entries.set(name, type);
  }

  validate(): void {
    for (const name of this.entries.keys()) {
      for (let p = posix.dirname(name); p !== "."; p = posix.dirname(p)) {
        const kind = this.entries.get(p);
        if (kind && kind !== "directory") {
          throw new Error("Invalid archive parent");
        }
      }
    }
  }
}

async function untar(file: string, cwd: string): Promise<void> {
  const entries = new ArchiveEntries();
  let invalid: unknown;
  await tar.t({
    file,
    strict: true,
    onReadEntry(entry) {
      try {
        if (entry.type === "SymbolicLink") {
          if (!entry.linkpath) throw new Error("Missing archive link target");
          safeName(entry.linkpath);
          entries.add(entry.path, "link");
        } else if (entry.type === "Directory") {
          entries.add(entry.path, "directory");
        } else if (entry.type === "File" || entry.type === "OldFile") {
          entries.add(entry.path, "file");
        } else {
          throw new Error("Unsupported archive member");
        }
      } catch (error) {
        invalid = error;
      }
    },
  });
  if (invalid) throw invalid;
  entries.validate();
  await tar.x({ cwd, file, strict: true, preserveOwner: false, noChmod: true });
}

async function unzip(file: string, cwd: string): Promise<void> {
  const entries = new ArchiveEntries();
  const archive = await new Promise<zip.ZipFile>((resolve, reject) =>
    zip.open(file, { lazyEntries: true, strictFileNames: true }, (err, z) =>
      err ? reject(err) : resolve(z!),
    ),
  );
  try {
    await new Promise<void>((resolve, reject) => {
      archive.on("end", resolve);
      archive.on("error", reject);
      archive.on("entry", (entry: zip.Entry) => {
        async function extract() {
          const dir = entry.fileName.endsWith("/");
          const type = (entry.externalFileAttributes >>> 16) & 0o170000;
          if (type && type !== (dir ? 0o040000 : 0o100000)) {
            throw new Error("Unsupported ZIP member");
          }
          entries.add(entry.fileName, dir ? "directory" : "file");
          const outPath = join(cwd, safeName(entry.fileName));
          await mkdir(dir ? outPath : dirname(outPath), { recursive: true });
          if (!dir) {
            const stream = await new Promise<NodeJS.ReadableStream>((ok, fail) =>
              archive.openReadStream(entry, (err, s) => (err ? fail(err) : ok(s!))),
            );
            await pipeline(stream, createWriteStream(outPath, { flags: "wx" }));
          }
          archive.readEntry();
        }
        extract().catch(reject);
      });
      archive.readEntry();
    });
    entries.validate();
  } finally {
    archive.close();
  }
}

export function unpackHidArchive(file: string, dir: string, windows: boolean): Promise<void> {
  return windows ? unzip(file, dir) : untar(file, dir);
}
