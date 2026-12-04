import assert from "node:assert/strict";
import { ContractWebPeer } from "../../peer/contract_web_peer.mjs";

export const bytes = hex => Uint8Array.from(Buffer.from(hex === "-" ? "" : hex, "hex"));
export function compare(actual, expected) {
  assert.deepEqual(Uint8Array.from(actual), bytes(expected));
}

// Both Web SDKs resolve the IVT profile themselves when FF03 is absent.
export function bluetoothHost(peer) {
  const write = Object.assign(new EventTarget(), {
    uuid: "0000ff02-0000-1000-8000-00805f9b34fb",
    properties: { write: true, writeWithoutResponse: true },
    writeValueWithoutResponse: b => peer.sendPacket(new Uint8Array(b)),
    writeValueWithResponse: b => peer.sendPacket(new Uint8Array(b)),
  });
  const notify = Object.assign(new EventTarget(), {
    uuid: "0000ff01-0000-1000-8000-00805f9b34fb",
    properties: { notify: true },
    async startNotifications() { return this; },
    async stopNotifications() { return this; },
  });
  const service = {
    uuid: "0000ff00-0000-1000-8000-00805f9b34fb",
    async getCharacteristic(uuid) {
      if (uuid.includes("ff02")) return write;
      if (uuid.includes("ff01")) return notify;
      throw new DOMException("Characteristic absent", "NotFoundError");
    },
  };
  const gatt = {
    connected: false, async connect() { this.connected = true; return this; },
    async getPrimaryService() { return service; }, disconnect() { this.connected = false; },
  };
  const device = Object.assign(new EventTarget(), { id: "contract", gatt, name: "Contract" });
  return { async getDevices() { return [device]; }, async requestDevice() { return device; } };
}

export class WebPeer extends ContractWebPeer {
  flowAfterTx(call, data) { this.feedback = { call, data }; }
  async sendPacket(data, signal) {
    await super.sendPacket(data, signal);
    if (this.packets.length === this.feedback?.call) this.pushFlow(this.feedback.data);
  }
  control(op, a) {
    const n = Number(a[0]);
    switch (op) {
      case "PEER_PUSH_RX": return this.pushRx(bytes(a[0]));
      case "PEER_PUSH_FLOW": return this.pushFlow(bytes(a[0]));
      case "PEER_SCHEDULE_RX": return this.schedule(n, () => this.pushRx(bytes(a[1])));
      case "PEER_SCHEDULE_FLOW": return this.schedule(n, () => this.pushFlow(bytes(a[1])));
      case "PEER_FLOW_AFTER_TX": return this.flowAfterTx(n, bytes(a[1]));
      case "PEER_READY": return this.setWriteReady(Boolean(n));
      case "PEER_SCHEDULE_READY": return this.schedule(n, () => this.setWriteReady(true));
      case "SCHEDULE_DISCONNECT": return this.schedule(n, () => this.disconnect());
      case "PEER_TX_RULE": return this.setTxRule(n, Number(a[1]));
      case "ASSERT_PACKET": return compare(this.packets.shift(), a[0]);
      case "ASSERT_TX_EMPTY": return assert.equal(this.packets.length, 0);
      case "PEER_INPUT": return this.hid.pushInput(n, bytes(a[1]));
      case "ASSERT_OUTPUT": {
        const { id, bytes: data } = this.outputs.shift();
        assert.equal(id, n);
        return compare(data, a[1]);
      }
      default: throw new Error("Unknown peer operation " + op);
    }
  }
}
