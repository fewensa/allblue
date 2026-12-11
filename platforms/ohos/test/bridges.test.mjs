import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import test from 'node:test';
import { AllblueBleBridge } from '../src/main/ets/AllblueBleBridge.ets';
import { AllblueClassicBridge } from '../src/main/ets/AllblueClassicBridge.ets';
import { AllblueUsbBridge } from '../src/main/ets/AllblueUsbBridge.ets';
import { AllblueHidBridge } from '../src/main/ets/AllblueHidBridge.ets';
import { AllblueNetBridge } from '../src/main/ets/AllblueNetBridge.ets';
import { AllblueSerialBridge } from '../src/main/ets/AllblueSerialBridge.ets';
import { AllblueOhosHost } from '../src/main/ets/AllblueOhosHost.ets';
import { AccessState, BridgeStatus, DisconnectKind, mapKitError } from '../src/main/ets/BridgeStatus.ets';
import { HostOperation as Op, uuidBytes, uuidText } from '../src/main/ets/HostProtocol.ets';
import { sanitizeDeviceText } from '../src/main/ets/DeviceText.ets';
import { access, ble, connection, kitError, native, permission, serialManager, socket, usbManager, wifiManager } from './kits.mjs';
import { serialKitLoads } from './register-mocks.mjs';

const UUID = '0000180d-0000-1000-8000-00805f9b34fb';
const status = (expected) => (error) => error.status === expected;
const tick = () => new Promise((resolve) => setImmediate(resolve));
const packet = (...bytes) => new Uint8Array(bytes);

test('descriptor text and platform statuses preserve canonical wire values', () => {
  assert.equal(sanitizeDeviceText('\u540d\0discarded'), '\u540d');
  assert.equal(sanitizeDeviceText('\0nonempty'), undefined);
  assert.equal(sanitizeDeviceText(null), undefined);
  assert.equal(sanitizeDeviceText('  '), '  ');
  for (const [platform, expected] of [[201, -3], [801, -7], [14400007, -8], [14400008, -5], [31400006, -4]]) {
    assert.equal(mapKitError(kitError(platform)).status, expected);
  }
  assert.equal(uuidText(uuidBytes(UUID)), UUID);
});

test('BLE scan fans out, parses bounded AD records and cleans up the last listener', async (t) => {
  const start = t.mock.method(ble, 'startBLEScan', (filters) => {
    assert.equal(filters, null, 'HarmonyOS requires null for an unfiltered BLE scan');
  });
  const stop = t.mock.method(ble, 'stopBLEScan');
  const bridge = new AllblueBleBridge();
  const first = bridge.scan();
  const second = bridge.scan();
  ble.emit('BLEDeviceFind', [{
    deviceId: 'adapter-id', deviceName: 'meter\0garbage', rssi: -60, connectable: true,
    data: packet(3, 3, 0x0d, 0x18, 5, 0xff, 0x4c, 0, 9, 8, 40, 0).buffer,
  }]);
  const record = await first.events.next(0);
  assert.equal(record.name, 'meter');
  assert.equal(record.local_name, 'meter');
  assert.deepEqual(record.service_uuids, [UUID]);
  assert.deepEqual(record.manufacturer_data, [[0x4c, [9, 8]]]);
  assert.deepEqual(await second.events.next(0), record);
  assert.deepEqual(bridge.list(), [record]);
  assert.equal(start.mock.callCount(), 1);
  first.close();
  assert.equal(stop.mock.callCount(), 0);
  second.close();
  assert.equal(stop.mock.callCount(), 1);
  assert.equal(ble.listenerCount('BLEDeviceFind'), 0);
});

function mockGatt(t, properties = { write: true, indicate: true }) {
  const client = Object.assign(new EventEmitter(), {
    connect() { this.emit('BLEConnectionStateChange', { state: 2 }); },
    disconnect() {},
    close() {},
    setBLEMtuSize(mtu) { this.emit('BLEMtuChange', mtu - 1); },
    async getServices() {
      return [{ serviceUuid: UUID, characteristics: [{
        serviceUuid: UUID, characteristicUuid: UUID, properties, descriptors: [],
      }] }];
    },
    async setCharacteristicChangeIndication() {},
    async setCharacteristicChangeNotification() {},
    async readCharacteristicValue() { return { characteristicValue: packet(10, 11).buffer }; },
    async writeCharacteristicValue() {},
  });
  t.mock.method(ble, 'createGattClientDevice', () => client);
  return client;
}

test('BLE negotiates MTU and serializes writes until acknowledgement', async (t) => {
  const client = mockGatt(t);
  const acks = [];
  const write = t.mock.method(client, 'writeCharacteristicValue', () => new Promise((resolve) => acks.push(resolve)));
  const indicate = t.mock.method(client, 'setCharacteristicChangeIndication');
  const bridge = new AllblueBleBridge();
  const session = await bridge.connect('peer', 64, 500);
  assert.equal(session.mtu(), 63);
  assert.equal(session.services()[0].characteristics[0].indicate, true);
  await session.subscribe(UUID, 200);
  assert.equal(indicate.mock.callCount(), 1);
  const first = session.write(UUID, packet(1), true, 200);
  const second = session.write(UUID, packet(2, 3), false, 200);
  assert.equal(write.mock.callCount(), 1);
  acks.shift()();
  assert.equal(await first, 1);
  await tick();
  assert.equal(write.mock.callCount(), 2);
  assert.equal(write.mock.calls[0].arguments[1], ble.GattWriteType.WRITE);
  assert.equal(write.mock.calls[1].arguments[1], ble.GattWriteType.WRITE_NO_RESPONSE);
  acks.shift()();
  assert.equal(await second, 2);
  assert.deepEqual(await session.read(UUID, 1, 200), packet(10));
  client.emit('BLECharacteristicChange', { characteristicUuid: UUID, characteristicValue: packet(5).buffer });
  assert.deepEqual(await session.notifications.next(0), { uuid: UUID, data: packet(5) });
  session.close();
});

test('BLE cancel keeps the handle; link loss rejects pending writes and events once', async (t) => {
  const client = mockGatt(t);
  t.mock.method(client, 'writeCharacteristicValue', () => new Promise(() => {}));
  const disconnected = [];
  const session = await new AllblueBleBridge().connect('peer', 0, 300, {
    onData() {}, onDisconnect: (kind) => disconnected.push(kind),
  });
  const pending = session.notifications.next(1000);
  session.cancel();
  await assert.rejects(pending, status(BridgeStatus.Cancelled));
  assert.equal(session.mtu(), 23);
  const write = session.write(UUID, packet(1), true, 100);
  const notify = session.notifications.next(1000);
  client.emit('BLEConnectionStateChange', { state: 0 });
  await assert.rejects(write, status(BridgeStatus.Disconnected));
  await assert.rejects(notify, status(BridgeStatus.Disconnected));
  session.close();
  assert.deepEqual(disconnected, [DisconnectKind.BluetoothLinkLost]);
  assert.equal(client.listenerCount('BLEConnectionStateChange'), 0);
});

test('Classic handles scan, bonded names, pairing and partial legacy RFCOMM reads', async (t) => {
  t.mock.method(connection, 'getPairedDevices', () => ['bonded']);
  const bridge = new AllblueClassicBridge();
  assert.deepEqual(bridge.list(), [{ id: 'bonded', name: 'bonded', paired: true }]);
  const scan = bridge.scan();
  connection.emit('bluetoothDeviceFind', ['found']);
  assert.equal((await scan.events.next(0)).name, 'found');
  scan.close();
  await bridge.pair('new', 100);
  let onRead;
  t.mock.method(socket, 'on', (event, _id, callback) => { assert.equal(event, 'sppRead'); onRead = callback; });
  const close = t.mock.method(socket, 'sppCloseClientSocket');
  const write = t.mock.method(socket, 'sppWrite');
  const session = await bridge.connect('peer', UUID, 0, true, 100);
  onRead(packet(7, 8, 9).buffer);
  assert.deepEqual(await session.read(2, 0), packet(7, 8));
  assert.deepEqual(await session.read(2, 0), packet(9));
  assert.equal(await session.write(packet(1), 100), 1);
  assert.equal(write.mock.callCount(), 1);
  const pending = session.read(4, 1000);
  access.emit('stateChange', access.BluetoothState.STATE_OFF);
  await assert.rejects(pending, status(BridgeStatus.Disconnected));
  session.close();
  assert.equal(close.mock.callCount(), 1);
});

test('a late Classic connect completion closes its unowned socket', async (t) => {
  let complete;
  t.mock.method(socket, 'sppConnect', (_id, _options, callback) => { complete = callback; });
  const close = t.mock.method(socket, 'sppCloseClientSocket');
  await assert.rejects(new AllblueClassicBridge().connect('peer', UUID, 0, false, 1), status(BridgeStatus.Timeout));
  complete(undefined, 42);
  assert.equal(close.mock.calls[0].arguments[0], 42);
});

const usbDevice = {
  name: 'usb:1', vendorId: 3, productId: 4, productName: ' reader\0junk', manufacturerName: '\0', serial: '',
  busNum: 1, devAddress: 2,
  configs: [{ id: 1, interfaces: [{
    id: 2, alternateSetting: 1, clazz: 3, subClass: 0, protocol: 0,
    endpoints: [
      { address: 0x81, attributes: 3, maxPacketSize: 64 },
      { address: 0x02, attributes: 2, maxPacketSize: 64 },
    ],
  }] }],
};

test('USB reports rights and busy claims, rolls back a failed alternate setting and closes once', async (t) => {
  t.mock.method(usbManager, 'getDevices', () => [usbDevice]);
  const usb = new AllblueUsbBridge();
  assert.equal(usb.list()[0].name, ' reader');
  assert.equal(usb.list()[0].manufacturer, undefined);
  await assert.rejects(usb.right('usb:1', false), status(BridgeStatus.Permission));
  t.mock.method(usbManager, 'requestRight', async () => true);
  await usb.right('usb:1', true);
  t.mock.method(usbManager, 'hasRight', () => true);
  const claim = t.mock.method(usbManager, 'claimInterface', () => -1);
  const release = t.mock.method(usbManager, 'releaseInterface');
  const close = t.mock.method(usbManager, 'closePipe');
  const session = usb.connect('usb:1');
  assert.throws(() => session.claim(2, 1), status(BridgeStatus.Busy));
  claim.mock.mockImplementation(() => 0);
  assert.equal(claim.mock.calls[0].arguments[2], false);
  const setting = t.mock.method(usbManager, 'setInterface', () => -1);
  assert.throws(() => session.claim(2, 1), status(BridgeStatus.Busy));
  assert.equal(release.mock.callCount(), 1);
  setting.mock.mockImplementation(() => 0);
  session.claim(2, 1);
  const transfer = t.mock.method(usbManager, 'bulkTransfer', async (_pipe, _ep, bytes) => bytes.length - 1);
  assert.deepEqual(await session.bulk(2, packet(1, 2), 0, 0), { length: 1, data: undefined });
  assert.equal(transfer.mock.calls[0].arguments[3], 1);
  session.close();
  session.close();
  assert.equal(release.mock.callCount(), 2);
  assert.equal(close.mock.callCount(), 1);
});

test('HID preserves Rust-selected report IDs on the API 12 control path', async (t) => {
  t.mock.method(usbManager, 'getDevices', () => [usbDevice]);
  t.mock.method(usbManager, 'hasRight', () => true);
  const control = t.mock.method(usbManager, 'usbControlTransfer', async (_pipe, params) => {
    if (params.bRequest === 1) {
      assert.equal(params.wValue, 0x0107);
      params.data.set([7, 77]);
      return 2;
    }
    assert.equal(params.bRequest, 9);
    assert.equal(params.wValue, 0x0200);
    assert.deepEqual(params.data, packet(0x5e));
    return params.data.length;
  });
  const usb = new AllblueUsbBridge();
  const hid = new AllblueHidBridge(usb);
  assert.equal(hid.list().length, 1);
  const session = usb.connect('usb:1');
  session.claim(2, 1);
  try {
    await assert.rejects(hid.interrupt(session, 0x81, packet(), 4, 30), status(BridgeStatus.Unsupported));
    assert.equal(hid.controlReport(session, 0xa1, 1, 0x0107, 99, packet(), 4, 30), undefined);
    assert.deepEqual((await hid.controlReport(session, 0xa1, 1, 0x0107, 2, packet(), 4, 30)).data, packet(7, 77));
    assert.equal((await hid.controlReport(session, 0x21, 9, 0x0200, 2, packet(0x5e), 0, 30)).length, 1);
    assert.equal(control.mock.callCount(), 2);
  } finally {
    session.close();
  }
});

test('HID interrupt probing preserves Permission and Busy and signals runtime Unsupported', async (t) => {
  t.mock.method(usbManager, 'getDevices', () => [usbDevice]);
  t.mock.method(usbManager, 'hasRight', () => true);
  const control = t.mock.method(usbManager, 'usbControlTransfer');
  const usb = new AllblueUsbBridge();
  const hid = new AllblueHidBridge(usb);
  usbManager.usbCancelTransfer = () => {};
  usbManager.usbSubmitTransfer = (params) => {
    params.buffer[0] = 55;
    params.callback(undefined, { status: 0, actualLength: 1 });
  };
  const session = usb.connect('usb:1');
  session.claim(2, 1);
  try {
    assert.equal(usb.supportsInterrupt(), true);
    assert.deepEqual((await hid.interrupt(session, 0x81, packet(), 4, 30)).data, packet(55));
    for (const code of [14400001, 14400007, 801]) {
      usbManager.usbSubmitTransfer = () => { throw kitError(code); };
      await assert.rejects(hid.interrupt(session, 0x81, packet(), 4, 30), status(mapKitError(kitError(code)).status));
    }
    assert.equal(control.mock.callCount(), 0);
  } finally {
    session.close();
    delete usbManager.usbSubmitTransfer;
    delete usbManager.usbCancelTransfer;
  }
});

test('native serial probes API support, validates options and releases failed opens', async (t) => {
  const hasCapability = t.mock.method(globalThis, 'canIUse', () => false);
  assert.deepEqual(await new AllblueSerialBridge().list(), []);
  await assert.rejects(new AllblueSerialBridge().open('1', 9600, 8, 0, 1, 0), status(BridgeStatus.Unsupported));
  assert.equal(serialKitLoads.count, 0);
  hasCapability.mock.mockImplementation(() => true);
  assert.deepEqual(await new AllblueSerialBridge().list(), []);
  assert.equal(serialKitLoads.count, 1);
  const bridge = new AllblueSerialBridge();
  const closes = [];
  Object.assign(serialManager, {
    getPortList: () => [{ portId: 1, deviceName: 'uart\0garbage' }],
    open() {}, close: (id) => closes.push(id), getAttribute() {}, setAttribute() { throw kitError(401); },
    read: async (_id, data) => { data[0] = 11; return 1; },
    write: async (_id, data) => data.length,
  });
  try {
    assert.deepEqual(await bridge.list(), [{ id: '1', name: 'uart' }]);
    await assert.rejects(bridge.open('1', 9600, 8, 0, 1, 1), status(BridgeStatus.Unsupported));
    await assert.rejects(bridge.open('1', 9600, 8, 0, 1, 0), status(BridgeStatus.InvalidArgument));
    const attributes = [];
    serialManager.setAttribute = (port, attr) => attributes.push([port, attr]);
    const session = await bridge.open('1', 9600, 8, 0, 2, 0);
    assert.deepEqual(attributes[0], [1, {
      baudRate: 9600, dataBits: 8, parity: 0, stopBits: serialManager.StopBits.STOPBIT_2,
    }]);
    assert.deepEqual(await session.read(4, 10), packet(11));
    assert.equal(await session.write(packet(1, 2), 10), 2);
    assert.throws(() => session.control(), status(BridgeStatus.Unsupported));
    session.close();
    assert.deepEqual(closes, [1, 1]);
  } finally {
    for (const name of Object.keys(serialManager)) if (name !== 'StopBits') delete serialManager[name];
  }
});

test('network lease restores previous binding and preserves a host override', async (t) => {
  let selected = { netId: 0 };
  t.mock.method(connection, 'getAllNets', async () => [{ netId: 101 }, { netId: 102 }]);
  t.mock.method(connection, 'getAppNet', async () => selected);
  const set = t.mock.method(connection, 'setAppNet', async (net) => { selected = net; });
  const bridge = new AllblueNetBridge();
  const lease = await bridge.acquire(101);
  await assert.rejects(bridge.acquire(102), status(BridgeStatus.Busy));
  await bridge.release(lease);
  assert.equal(selected.netId, 0);
  const lease2 = await bridge.acquire(102);
  selected = { netId: 101 };
  await bridge.release(lease2);
  assert.equal(set.mock.callCount(), 3);
  assert.throws(() => bridge.hotspot(), status(BridgeStatus.Unsupported));
  const wifi = t.mock.method(wifiManager, 'getLinkedInfo', async () => ({
    connState: wifiManager.ConnState.CONNECTED, ssid: 'my-wifi\0tail', bssid: '\0', frequency: 2412, ipAddress: 0xc0a80108,
  }));
  t.mock.method(connection, 'getConnectionProperties', async (net) => ({
    interfaceName: 'wlan0', linkAddresses: [{ address: { address: net.netId === 102 ? '192.168.1.8' : '10.0.0.1' } }],
  }));
  assert.deepEqual(await bridge.wifiInfo(), {
    ssid: 'my-wifi', bssid: undefined, frequency_mhz: 2412, local_ip: '192.168.1.8', network_handle: 102,
    interface_name: 'wlan0',
  });
  wifi.mock.mockImplementation(async () => ({ connState: 0 }));
  await assert.rejects(bridge.wifiInfo(), status(BridgeStatus.NotFound));
});

test('host preflight prompts only with a live UI context and preserves replaced UI context', async (t) => {
  const context = { applicationInfo: { accessTokenId: 7 }, getApplicationContext() { return this; } };
  const host = AllblueOhosHost.install(context);
  assert.equal(AllblueOhosHost.install(context), host);
  assert.equal(native.calls, 1);
  const probe = await native.request(Op.Probe);
  assert.equal(probe.value, native.capabilities);
  t.mock.method(permission, 'checkAccessTokenSync', (token, name) => {
    assert.equal(token, 7);
    return name.endsWith('ACCESS_BLUETOOTH') ? -1 : 0;
  });
  const prompt = t.mock.method(permission, 'requestPermissionsFromUser', async () => ({ authResults: [-1] }));
  assert.equal((await native.request(Op.Access, { arg0: 1 })).value, AccessState.PermissionNeeded);
  assert.equal((await native.request(Op.Access, { arg0: 1, flags: 1 })).value, AccessState.RequiresOperation);
  const priorUi = {};
  const nextUi = {};
  host.setUiAbilityContext(priorUi);
  host.setUiAbilityContext(nextUi);
  host.clearUiAbilityContext(priorUi);
  assert.equal((await native.request(Op.Access, { arg0: 1, flags: 1 })).value, AccessState.Denied);
  assert.equal(prompt.mock.calls[0].arguments[0], nextUi);
  host.clearUiAbilityContext(nextUi);
  assert.equal((await native.request(Op.Access, { arg0: 5 })).value, AccessState.Ready);
});

test('host returns timeout for empty scans, wakes cancellation, and retires an unaccepted handle', async () => {
  const reply = await native.request(Op.BleScan);
  const handle = reply.value;
  assert.ok(handle > 0);
  assert.equal((await native.request(Op.ScanNext, { handle, timeoutMs: 0 })).status, BridgeStatus.Timeout);
  const waiting = native.request(Op.ScanNext, { handle, timeoutMs: 1000 });
  await native.request(Op.Cancel, { handle });
  assert.equal((await waiting).status, BridgeStatus.Cancelled);
  await native.request(Op.Close, { handle });
  assert.equal((await native.request(Op.ScanNext, { handle })).status, BridgeStatus.Disconnected);
  const late = await native.request(Op.BleScan, {}, false);
  await tick();
  assert.equal((await native.request(Op.ScanNext, { handle: late.value })).status, BridgeStatus.Disconnected);
  assert.equal((await native.request(0xffff)).status, BridgeStatus.Unsupported);
});

test('Classic natural completion reaches the host after its queued discovery hits', async (t) => {
  const probe = t.mock.method(connection, 'isBluetoothDiscovering', () => false);
  const started = await native.request(Op.ClassicScan);
  assert.equal(started.status, 0);
  connection.emit('bluetoothDeviceFind', ['seen']);
  const device = await native.request(Op.ScanNext, { handle: started.value });
  assert.equal(JSON.parse(new TextDecoder().decode(device.data)).id, 'seen');
  const end = await native.request(Op.ScanNext, { handle: started.value, timeoutMs: 2000 });
  assert.equal(end.value, 2);
  assert.equal(end.data, undefined);
  assert.equal(probe.mock.callCount(), 1);
  assert.equal((await native.request(Op.Close, { handle: started.value })).status, 0);
  assert.equal((await native.request(Op.Cancel, { handle: started.value })).status, BridgeStatus.Disconnected);
});

test('host uses the service UUID to disambiguate equal BLE characteristic UUIDs', async (t) => {
  const client = mockGatt(t);
  const other = '0000180f-0000-1000-8000-00805f9b34fb';
  t.mock.method(client, 'getServices', async () => [UUID, other].map((serviceUuid) => ({
    serviceUuid, characteristics: [{
      serviceUuid, characteristicUuid: UUID, properties: { read: true }, descriptors: [],
    }],
  })));
  const read = t.mock.method(client, 'readCharacteristicValue');
  const opened = await native.request(Op.BleConnect, { text: 'peer' });
  assert.equal(opened.status, 0);
  const args = { handle: opened.value, uuid: uuidBytes(UUID), readLimit: 2 };
  assert.equal((await native.request(Op.BleRead, args)).status, BridgeStatus.InvalidArgument);
  assert.equal((await native.request(Op.BleRead, { ...args, text: other })).status, 0);
  assert.equal(read.mock.calls[0].arguments[0].serviceUuid, other);
  await native.request(Op.Close, { handle: opened.value });
});
