import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { WebPeer, bluetoothHost } from "../ts/web-peer.mjs";

const [compiled, , transcript, wasm] = process.argv.slice(2);
globalThis.self = globalThis;
globalThis.isSecureContext = true;
globalThis.contractText = await readFile(transcript, "utf8");
globalThis.contractWasm = new Uint8Array(await readFile(wasm));
let peer;
globalThis.contractInit = (maxPacketSize, fallback, hid, features) => {
  peer = new WebPeer({ maxPacketSize });
  if (fallback) Object.defineProperty(navigator, "bluetooth", { configurable: true, value: bluetoothHost(peer) });
  if (hid) {
    peer.hid = peer.webHidHost({ features });
    Object.defineProperty(navigator, "hid", { configurable: true, value: peer.hid });
  }
};
globalThis.contractControl = (op, args) => peer.control(op, args);
globalThis.contractListen = (onData, onFlowControl, onWriteReady, onDisconnected) =>
  peer.start({ onData, onFlowControl, onWriteReady, onDisconnected });
globalThis.contractSend = async b => {
  try { await peer.sendPacket(b); return 0; }
  catch (error) { if (typeof error.status === "number") return error.status; throw error; }
};
const completion = new Promise((resolve, reject) => {
  globalThis.contractDone = error => error == null ? resolve() : reject(new Error(error));
});
await import(pathToFileURL(compiled));
await completion;
