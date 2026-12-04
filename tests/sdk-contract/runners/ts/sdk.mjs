import { Worker } from "node:worker_threads";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { bytes, WebPeer, bluetoothHost } from "./web-peer.mjs";

const root = new URL("../../../../", import.meta.url);
const requirePackage = name => createRequire(new URL("ts/packages/" + name + "/package.json", root));
const modes = { 0: "default", 1: "single-packet", 2: "chunked", 3: "ivt-ff03", 1000: "custom-flow" };

class NativePeer {
  constructor() { this.invoke = createRequire(import.meta.url)(resolve(process.env.ALLBLUE_LIB_DIR, "contract.node")); }
  call(op, a = 0, b = 0, data = []) { assert.equal(this.invoke(op, a, b, Buffer.from(data)), 0, op); }
  async control(op, args) {
    if (op === "PEER_PUSH_FLOW") {
      const worker = new Worker(new URL("./flow-worker.mjs", import.meta.url), {
        workerData: { addon: resolve(process.env.ALLBLUE_LIB_DIR, "contract.node"), bytes: bytes(args[0]) },
      });
      const result = await new Promise((ok, fail) => {
        worker.once("error", fail); worker.once("message", ok);
      });
      assert.equal(result, 0);
      return;
    }
    const withBytes = ["PEER_PUSH_RX", "PEER_PUSH_FLOW", "PEER_SCHEDULE_RX", "PEER_SCHEDULE_FLOW",
      "PEER_FLOW_AFTER_TX", "ASSERT_PACKET", "ASSERT_OUTPUT", "PEER_INPUT"].includes(op);
    this.call(op, withBytes && args.length === 1 ? 0 : Number(args[0] ?? 0),
      op === "PEER_TX_RULE" ? Number(args[1]) : 0, withBytes ? bytes(args.at(-1)) : []);
  }
}

export async function sdk(mode) {
  const name = mode.slice(3);
  const api = requirePackage(name)("@allbluex/" + name);
  if (name === "node") {
    const { ALLBlueHidDevice } = requirePackage("hid")("@allbluex/hid");
    return {
      radio: api.WifiHotspot,
      net: api.ALLBlue,
      transports: api.transports,
      wifiBandFromFrequencyMhz: api.wifiBandFromFrequencyMhz,
      async channel(capacity, mode, mtu, fallback) {
        const peer = new NativePeer();
        peer.call("configure", capacity, mode); peer.call("transport", mtu, Number(fallback));
        return [peer, await api.ALLBlue.open({ transport: "serial", path: "contract" })];
      },
      async hid(features) {
        const peer = new NativePeer();
        peer.call("features", features);
        return [peer, await ALLBlueHidDevice.open("contract")];
      },
    };
  }
  if (name === "web") {
    const wasm = process.env.ALLBLUE_WASM ?? new URL("dart/packages/allblue/lib/wasm/allblue_wasm.wasm", root);
    api.configureWasm(await readFile(wasm));
  }
  const { errorFromStatus } = requirePackage(name)("@allbluex/core");
  return {
    miniAppHotspot: api.MiniAppWifiHotspot,
    transports: api.transports,
    wifiBandFromFrequencyMhz: api.wifiBandFromFrequencyMhz,
    async channel(ringCapacity, code, maxPacketSize, fallback) {
      const writeMode = modes[code];
      const peer = new WebPeer({ maxPacketSize, writeMode, errorFromStatus });
      peer.writeTiming = { writeStallTimeoutMs: 500 };
      const endpoint = { ...peer.writeTiming, transport: "ble", deviceId: "contract", profile: "ivt-ff00",
        writeMode, ringCapacity, overrideChunkSize: maxPacketSize };
      if (name === "miniapp") {
        const host = peer.miniAppHost({ flow: !fallback && code !== 0 });
        const channel = await api.createMiniAppALLBlue({ api: host, platform: "android" }).open(endpoint);
        return [peer, channel];
      }
      if (fallback) {
        Object.defineProperty(navigator, "bluetooth", { configurable: true, value: bluetoothHost(peer) });
        return [peer, await api.ALLBlue.open(endpoint)];
      }
      return [peer, await api.WebALLBlueChannel.create(peer, { ringCapacity })];
    },
    async hid(features) {
      const { ALLBlueHidDevice } = requirePackage("hid")("@allbluex/hid/web");
      const peer = new WebPeer();
      peer.hid = peer.webHidHost({ features: Boolean(features) });
      Object.defineProperty(navigator, "hid", { configurable: true, value: peer.hid });
      return [peer, await ALLBlueHidDevice.open((await ALLBlueHidDevice.devices())[0])];
    },
  };
}
