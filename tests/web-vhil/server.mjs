import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "build");
const port = Number(process.env.VHIL_PORT ?? 41793);

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
};

const server = createServer(async (req, res) => {
  const urlPath = (req.url ?? "/").split("?")[0];
  const file = urlPath === "/" ? "index.html" : urlPath.replace(/^\/+/, "");
  if (file.includes("..")) {
    res.writeHead(400).end("Bad path");
    return;
  }
  try {
    const data = await readFile(join(root, file));
    res.writeHead(200, { "Content-Type": MIME[extname(file)] ?? "application/octet-stream" });
    res.end(data);
  } catch {
    res.writeHead(404).end("Not found");
  }
});

server.listen(port, "127.0.0.1", () => {
  console.log(`ALLBlue Web vHIL server listening on http://127.0.0.1:${port}`);
});
