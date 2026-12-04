import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlue, UnsupportedError } from "@allbluex/web";

test("the browser cannot open raw TCP to observe socket addresses", async () => {
  await assert.rejects(ALLBlue.open({
    transport: "net", protocol: "tcp", host: "127.0.0.1", port: 9100,
  }), UnsupportedError);
});
