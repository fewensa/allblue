/** Programmable WebTransportAdapter and MiniApp BLE host over the same packet recorder. */
export class ContractWebPeer {
  #callbacks;
  #timers = new Set();
  #listeners = new Map();
  #writes = 0;
  #fault;
  #ready = true;
  #waiters = new Set();
  #closed = false;
  packets = [];
  outputs = [];
  features = new Map();

  constructor({ maxPacketSize = 64, writeMode = "chunked", errorFromStatus } = {}) {
    this.initialMaxPacketSize = maxPacketSize;
    this.defaultWriteMode = writeMode;
    this.errorFromStatus = errorFromStatus ?? ((status, message) => Object.assign(new Error(message), { status }));
  }
  async start(callbacks) {
    this.#callbacks = callbacks;
    callbacks.onWriteReady(this.#ready);
  }
  setTxRule(call, status, packetSize) {
    this.#fault = { call, status };
    if (packetSize !== undefined) this.#callbacks?.onMaxPacketSize(packetSize);
  }
  setWriteReady(ready) {
    this.#ready = ready;
    this.#callbacks?.onWriteReady(ready);
    if (ready) for (const wake of this.#waiters) wake();
  }
  async sendPacket(bytes, signal) {
    signal?.throwIfAborted();
    if (!this.#ready && !this.#closed) {
      await new Promise((resolve, reject) => {
        const finish = () => {
          signal?.removeEventListener("abort", finish);
          this.#waiters.delete(finish);
          if (signal?.aborted) reject(signal.reason);
          else resolve();
        };
        this.#waiters.add(finish);
        signal?.addEventListener("abort", finish, { once: true });
      });
    }
    if (this.#closed) throw this.errorFromStatus(-5, "Peer disconnected");
    if (++this.#writes === this.#fault?.call) throw this.errorFromStatus(this.#fault.status, "Scripted write failure");
    this.packets.push(Uint8Array.from(bytes));
  }
  schedule(delayMs, action) {
    const timer = setTimeout(() => {
      this.#timers.delete(timer);
      action();
    }, delayMs);
    this.#timers.add(timer);
  }
  #emit(event, value) {
    for (const listener of this.#listeners.get(event) ?? []) listener(value);
  }
  #packet(characteristicId, bytes) {
    this.#emit("BLECharacteristicValueChange", {
      deviceId: "contract", serviceId: "ff00", characteristicId, value: Uint8Array.from(bytes).buffer,
    });
  }
  pushRx(bytes) {
    this.#callbacks?.onData(Uint8Array.from(bytes));
    this.#packet("ff01", bytes);
  }
  pushFlow(bytes) {
    this.#callbacks?.onFlowControl(Uint8Array.from(bytes));
    this.#packet("ff03", bytes);
  }
  async close() {
    this.#closed = true;
    for (const timer of this.#timers) clearTimeout(timer);
    this.#timers.clear();
    for (const wake of this.#waiters) wake();
  }
  async disconnect() {
    await this.close();
    this.#callbacks?.onDisconnected();
    this.#emit("BLEConnectionStateChange", { deviceId: "contract", connected: false });
  }
  webHidHost({ features = true } = {}) {
    const peer = this;
    const input = new Set();
    const hostEvents = new EventTarget();
    const device = {
      vendorId: 1, productId: 1, productName: "Contract HID", collections: [], opened: false,
      async open() { this.opened = true; },
      async close() { this.opened = false; },
      async sendReport(id, payload) {
        this.check();
        peer.outputs.push({ id, bytes: Uint8Array.from(new Uint8Array(payload)) });
      },
      check() {
        if (!this.opened) throw new DOMException("Device disconnected", "NetworkError");
      },
      async sendFeatureReport(id, payload) {
        this.check();
        if (!features) throw new DOMException("Features unavailable", "NotSupportedError");
        peer.features.set(id, Uint8Array.from(new Uint8Array(payload)));
      },
      async receiveFeatureReport(id) {
        this.check();
        if (!features) throw new DOMException("Features unavailable", "NotSupportedError");
        const bytes = peer.features.get(id) ?? new Uint8Array();
        const framed = id ? Uint8Array.of(id, ...bytes) : bytes.slice();
        return new DataView(framed.buffer);
      },
      addEventListener(type, listener) { if (type === "inputreport") input.add(listener); },
      removeEventListener(type, listener) { if (type === "inputreport") input.delete(listener); },
    };
    return Object.assign(hostEvents, {
      async getDevices() { return [device]; },
      async requestDevice() { return [device]; },
      pushInput(id, bytes) {
        device.check();
        for (const receive of input) {
          receive({ device, reportId: id, data: new DataView(Uint8Array.from(bytes).buffer) });
        }
      },
      async disconnect() {
        await device.close();
        hostEvents.dispatchEvent(Object.assign(new Event("disconnect"), { device }));
      },
    });
  }
  miniAppHost({ flow = true } = {}) {
    const host = { getSetting({ success }) { success({ authSetting: { "scope.bluetooth": true } }); } };
    for (const event of ["BLECharacteristicValueChange", "BLEConnectionStateChange", "BLEMTUChange",
                         "BluetoothDeviceFound"]) {
      const listeners = new Set();
      this.#listeners.set(event, listeners);
      host["on" + event] = callback => listeners.add(callback);
      host["off" + event] = callback => listeners.delete(callback);
    }
    for (const op of ["openBluetoothAdapter", "startBluetoothDevicesDiscovery", "stopBluetoothDevicesDiscovery",
                      "createBLEConnection", "notifyBLECharacteristicValueChange"])
      host[op] = ({ success }) => success({});
    host.closeBLEConnection = async ({ success }) => { await this.close(); success({}); };
    host.getConnectedBluetoothDevices = host.getBluetoothDevices = ({ success }) =>
      success({ devices: [{ deviceId: "contract", name: "Contract peer", connectable: true }] });
    host.getBLEDeviceServices = ({ success }) => success({ services: [{ uuid: "ff00" }] });
    host.getBLEDeviceCharacteristics = ({ success }) => success({ characteristics: [
      { uuid: "ff01", properties: { notify: true } }, { uuid: "ff02", properties: { write: true } },
      ...(flow ? [{ uuid: "ff03", properties: { notify: true } }] : []),
    ] });
    host.setBLEMTU = ({ success }) => success({ mtu: this.initialMaxPacketSize + 3 });
    // Inject platform-native BLE errors where the host defines a matching
    // status. Custom hosts can also reject with a typed SDK error.
    const hostCode = new Map([[-2, 10004], [-3, 10001], [-4, 10012], [-5, 10006], [-9, 10003]]);
    host.writeBLECharacteristicValue = ({ value, success, fail }) =>
      this.sendPacket(new Uint8Array(value)).then(() => success({}), error => {
        const code = hostCode.get(error.status);
        fail(code === undefined ? error : { errCode: code, errMsg: error.message });
      });
    return host;
  }
}
