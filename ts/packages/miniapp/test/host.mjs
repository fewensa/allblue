export const ivt = {
  FF02: { writeWithoutResponse: true }, FF01: { notify: true }, FF03: { indicate: true },
};
export const full = id => `0000${id.toLowerCase()}-0000-1000-8000-00805f9b34fb`;
export const tick = () => new Promise(resolve => setImmediate(resolve));
export function fixture({ profiles = { FF00: ivt }, platform = "ios", promise = false } = {}) {
  const calls = [];
  const listeners = new Map();
  const api = { getDeviceInfo: () => ({ platform }) };
  const handlers = {};
  const defaults = {
    getSetting: () => ({ authSetting: { "scope.bluetooth": true } }),
    getBLEDeviceServices: () => ({ services: Object.keys(profiles).map(uuid => ({ uuid })) }),
    getBLEDeviceCharacteristics: o => ({ characteristics: Object.entries(profiles[o.serviceId])
      .map(([uuid, properties]) => ({ uuid, properties })) }),
    getBluetoothDevices: () => ({ devices: [] }),
    getConnectedBluetoothDevices: () => ({ devices: [] }),
    setBLEMTU: o => ({ mtu: o.mtu }),
  };
  const operations = ["openBluetoothAdapter", "startBluetoothDevicesDiscovery", "stopBluetoothDevicesDiscovery",
    "createBLEConnection", "closeBLEConnection", "writeBLECharacteristicValue", "readBLECharacteristicValue",
    "notifyBLECharacteristicValueChange", ...Object.keys(defaults)];
  for (const name of operations) {
    api[name] = options => {
      calls.push({ name, ...options });
      if (handlers[name]) return handlers[name](options);
      const result = { errMsg: name + ":ok", ...defaults[name]?.(options) };
      options.success(result);
      if (promise) return Promise.reject({ errMsg: "late duplicate" });
    };
  }
  for (const name of ["BluetoothAdapterStateChange", "BluetoothDeviceFound", "BLECharacteristicValueChange", "BLEConnectionStateChange", "BLEMTUChange"]) {
    const set = new Set();
    listeners.set(name, set);
    api["on" + name] = cb => set.add(cb);
    api["off" + name] = cb => set.delete(cb);
  }
  function emit(name, event) { for (const cb of listeners.get(name)) cb(event); }
  function packet(id, bytes, deviceId = "printer", serviceId = "FF00") {
    emit("BLECharacteristicValueChange", { deviceId, serviceId, characteristicId: id, value: Uint8Array.from(bytes).buffer });
  }
  return { api, handlers, calls, emit, packet, listeners, named: name => calls.filter(c => c.name === name) };
}
