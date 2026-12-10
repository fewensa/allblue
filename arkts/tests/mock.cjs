const path = require('node:path');
const assert = require('node:assert/strict');

function sdkModule(name) {
  return require(path.join(process.env.ALLBLUE_ARKTS_TEST_BUILD, name));
}

function observer(sink, initial, listeners) {
  if (listeners) listeners.push(sink);
  if (initial !== undefined) sink.push(initial);
  let stopped = 0;
  return async () => {
    assert.equal(++stopped, 1, 'native stop called once');
    if (listeners) listeners.splice(listeners.indexOf(sink), 1);
  };
}

const sample = new Uint8Array([0x00, 0x42, 0x00, 0xff]);
const deviceRecords = [
  { id: 'B\0\0', name: 'BLE Printer\0ignored', detail: {
    kind: 'ble', rssi: -30, connectable: true, serviceUuids: ['ff00'], localName: 'Printer\0\0',
    address: '00:01\0', manufacturerData: [{ companyId: 123, data: sample }],
  } },
  { id: 'C', name: 'Classic', detail: { kind: 'classic', paired: true, sppUuids: [], mfiProtocols: [] } },
  { id: 'U', name: '\0', detail: { kind: 'usb', vid: 10, pid: 20, serialNumber: 'usb\0suffix', interfaceNumber: 1 } },
  { id: 'S', name: null, detail: { kind: 'serial', path: '/dev/tty0\0garbage', vid: 10, pid: 20 } },
  { id: 'tcp://localhost:9000', name: null, detail: {
    kind: 'net', host: 'localhost', port: 9000, protocol: 'tcp', hostname: 'Printer\0',
    serviceInstanceName: 'Print service\0', rawProbeResponse: sample,
  } },
];
const hidRecord = { id: 'H\0H', path: '/devices/hid0\0garbage', vid: 42, pid: 123, releaseNumber: 3,
  usagePage: 1, usage: 2, busType: 1, serialNumber: 'unit\0ignored', manufacturer: 'OEM\0', product: '\0',
  maxInputReportLen: 64, maxOutputReportLen: 64, maxFeatureReportLen: 64 };

function writeResult(data, onSubmitted) {
  onSubmitted?.();
  onSubmitted?.();
  return { outcome: 0, confirmation: 2, confirmedBytes: data.length, submittedUnknownBytes: 0,
    unsubmittedBytes: 0, observesSubmission: onSubmitted !== undefined };
}

class MockChannel {
  constructor() {
    this.closeCalls = 0;
    this.rawState = 1;
    this.cause = undefined;
    this.dataObservers = [];
    this.packetObservers = [];
    this.stateObservers = [];
    this.mtuObservers = [];
    this.readCalls = [];
    this.writes = [];
    this.mtuValue = { attMtu: 123, maxWritePayload: 120, peerLimit: 80, effectivePayload: 80 };
  }
  state() { return this.rawState; }
  maxPacketSize() { return 80; }
  disconnectReason() { return this.cause; }
  async netInfo() { return { localIp: '127.0.0.1', remoteIp: '127.0.0.2', remotePort: 9100 }; }
  async write(data, mode, options) { this.writes.push({ data, mode, options }); }
  async writeReport(data, mode, characteristicUuid, withResponse, onSubmitted) {
    this.writes.push({ data, mode, characteristicUuid, withResponse });
    return writeResult(data, onSubmitted);
  }
  cancelWrites() { this.cancelled = true; }
  async read(length, ms, exact, signal) {
    this.readCalls.push({ length, ms, exact, signal });
    return sample.subarray(0, length);
  }
  async tryRead(length) { return sample.subarray(0, length); }
  async clearReadBuffer() { this.clearCalls = (this.clearCalls ?? 0) + 1; }
  watch(sink, capacity) { this.dataCapacity = capacity; return observer(sink, undefined, this.dataObservers); }
  watchPackets(sink) { return observer(sink, undefined, this.packetObservers); }
  watchState(sink) { return observer(sink, this.rawState, this.stateObservers); }
  async setCustomFlow(config) { this.flow = config; }
  async readCharacteristic(uuid, serviceUuid, timeoutMs) {
    this.gattRead = { uuid, serviceUuid, timeoutMs };
    return sample;
  }
  async mtu() { return this.mtuValue; }
  watchMtu(sink) { return observer(sink, this.mtuValue, this.mtuObservers); }
  async profileInfo() { return { serviceUuid: 'ff00', writeUuid: 'ff02', writeWithResponse: true, writeMode: 'default' }; }
  async close() {
    this.closeCalls++;
    this.rawState = 3;
    this.cause ??= { kind: 1 };
    this.stateObservers.slice().forEach(s => s.push(3));
  }
}

class MockHid {
  constructor() { this.watchers = []; this.closeCalls = 0; }
  async writeOutputReport(reportId, payload) { this.output = { reportId, payload }; return payload.length; }
  async writeReport(reportId, payload, onSubmitted) {
    this.output = { reportId, payload };
    return { ...writeResult(payload, onSubmitted), confirmation: 1 };
  }
  cancelWrites() { this.cancelled = true; }
  async readInputReport(maxBytes, timeoutMs) {
    this.timeoutMs = timeoutMs;
    return { reportId: 42, data: sample.subarray(0, maxBytes) };
  }
  async clearReadBuffer() { this.cleared = true; }
  async sendFeatureReport(reportId, payload) { this.feature = { reportId, payload }; }
  async getFeatureReport(reportId, maxLength) {
    if (reportId === this.feature.reportId) return this.feature.payload.subarray(0, maxLength);
    throw new (sdkModule('Native').NativeStatusError)(-2, 'missing report');
  }
  watchInputReports(sink, capacity) {
    this.capacity = capacity;
    return observer(sink, undefined, this.watchers);
  }
  async close() { this.closeCalls++; }
}

class MockApi {
  constructor() {
    this.opened = [];
    this.discoveries = [];
    this.discoveryListeners = [];
    this.hidDiscoveryListeners = [];
    this.hotspot = { ssid: 'Printer', localIp: '127.0.0.1', binding: { interfaceIndex: 1 } };
  }
  supportedTransports() { return 0b111111; }
  async devices(transport) { return transport === 0 ? deviceRecords : [deviceRecords[transport - 1]]; }
  discover(transport, options, sink) {
    this.discoveries.push({ transport, options });
    const list = transport === 0 ? deviceRecords : [deviceRecords[transport - 1]];
    const { ALLBlueDevice } = sdkModule('Device');
    list.forEach(record => {
      if (!options.filter || options.filter(new ALLBlueDevice(record))) sink.push(record);
    });
    return observer(sink, undefined, this.discoveryListeners);
  }
  async isDiscovering() { return this.discoveryListeners.length > 0; }
  watchDiscoveryState(transport, sink) { this.discoveringTransport = transport; return observer(sink, true); }
  async open(endpoint, options) {
    const channel = new MockChannel();
    this.opened.push({ endpoint, options, channel });
    return channel;
  }
  async openBle(endpoint, options) { return this.open(endpoint, options); }
  async openCustomLoopback() { return new MockChannel(); }
  async access(request, interactive, signal) {
    this.accessCall = { request, interactive, signal };
    return { status: interactive ? 0 : 1, endpoint: interactive ? request.endpoint : undefined };
  }
  async bleAdapterState() { return 'on'; }
  watchBleAdapterState(sink) { return observer(sink, 'off'); }
  async showAccessoryPicker(timeoutMs) { this.accessoryTimeout = timeoutMs; }
  watchAccessories(sink) { return observer(sink, { attached: true, device: deviceRecords[1] }); }
  async netInterfaces() { return [this.hotspot]; }
  async acquireProcessNetwork(target) {
    this.bound = target;
    return { close: async () => { this.bindCloses = (this.bindCloses ?? 0) + 1; } };
  }
  async scanWifi(timeout) { this.scanTimeout = timeout; return [this.hotspot]; }
  async currentNetwork() { return this.hotspot; }
  async connectWifi(config) {
    this.hotspotConfig = config;
    return { info: this.hotspot, watchState: sink => observer(sink, 'connected'),
      close: async () => { this.wifiClosed = true; } };
  }
  cancelWifiConnect() { this.wifiCancelled = true; }
  async hidDevices() { return [hidRecord]; }
  hidDiscover(interactive, capacity, sink) {
    this.hidDiscovery = { interactive, capacity };
    return observer(sink, hidRecord, this.hidDiscoveryListeners);
  }
  async hidIsDiscovering() { return this.hidDiscoveryListeners.length > 0; }
  hidWatchDiscoveryState(sink) { return observer(sink, true); }
  async hidOpen(path, options, filters) {
    this.hidArgs = { path, options, filters };
    this.hid = new MockHid();
    return this.hid;
  }
  async hidOpenCustomLoopback() { return new MockHid(); }
}

function installMock() {
  const mock = new MockApi();
  sdkModule('Native').bindNative(mock);
  return mock;
}

module.exports = { deviceRecords, installMock, MockChannel, observer, sample, sdkModule };
