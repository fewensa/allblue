import { createRequire } from "node:module";
import { parentPort, workerData } from "node:worker_threads";

const invoke = createRequire(import.meta.url)(workerData.addon);
parentPort.postMessage(invoke("PEER_PUSH_FLOW", 0, 0, Buffer.from(workerData.bytes)));
