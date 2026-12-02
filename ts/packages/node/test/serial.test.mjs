import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import test from "node:test";
import { ALLBlue } from "@allbluex/node";

test("Linux serial PTY exchanges binary bytes in both directions", { skip: process.platform !== "linux" }, async () => {
  const peer = spawn("python3", ["-u", "-c", [
    "import os, pty, tty",
    "master, slave = pty.openpty()",
    "tty.setraw(slave)",
    "print(os.ttyname(slave), flush=True)",
    "while True:",
    "    packet = os.read(master, 4096)",
    "    os.write(master, bytes(x ^ 255 for x in packet))",
  ].join("\n")], { stdio: ["ignore", "pipe", "inherit"] });
  const lines = createInterface({ input: peer.stdout });
  try {
    const [path] = await once(lines, "line");
    await using ch = await ALLBlue.open({ transport: "serial", path, baudRate: 115200, dataBits: 8,
      stopBits: 1, parity: "none", flowControl: "none" });
    const data = Uint8Array.of(0, 10, 13, 128, 255);
    const reader = ch.watch().getReader();
    await ch.write(data);
    assert.deepEqual(await ch.readExact(data.length, { timeoutMs: 2000 }), data.map(x => x ^ 255));
    const received = [];
    while (received.length < data.length) received.push(...(await reader.read()).value);
    assert.deepEqual(Uint8Array.from(received), data.map(x => x ^ 255));
    await reader.cancel();
  } finally {
    lines.close();
    const exited = once(peer, "exit");
    peer.kill();
    await exited;
  }
});
