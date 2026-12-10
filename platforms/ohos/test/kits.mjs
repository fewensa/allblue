import { EventEmitter } from 'node:events';

export const kitError = (code, message = 'mock kit failure') => Object.assign(new Error(message), { code });
export const util = { TextEncoder: class { encodeInto(text) { return new TextEncoder().encode(text); } } };
export const common = {};
export const Permissions = undefined;

const adapter = new EventEmitter();
export const access = Object.assign(adapter, {
  BluetoothState: { STATE_ON: 2, STATE_OFF: 0, STATE_TURNING_OFF: 3 },
  getState: () => 2,
});
const transportConnection = new EventEmitter();
export const connection = Object.assign(transportConnection, {
  BondState: { BOND_STATE_BONDED: 2, BOND_STATE_INVALID: 0 },
  getRemoteDeviceName: (id) => id + '\0description',
  getPairedDevices: () => [],
  getPairState: () => 0,
  startBluetoothDiscovery() {},
  stopBluetoothDiscovery() {},
  isBluetoothDiscovering: () => true,
  pairDevice: async (id) => connection.emit('bondStateChange', { deviceId: id, state: 2 }),
  getAllNets: async () => [],
  getAppNet: async () => ({ netId: 0 }),
  setAppNet: async () => {},
  NetBearType: { BEARER_WIFI: 1 },
  getNetCapabilities: async () => ({ bearerTypes: [1] }),
  getConnectionProperties: async () => ({ interfaceName: 'wlan0' }),
});
export const ble = Object.assign(new EventEmitter(), {
  GattWriteType: { WRITE: 1, WRITE_NO_RESPONSE: 2 },
  startBLEScan() {},
  stopBLEScan() {},
  createGattClientDevice: () => { throw kitError(801); },
});
export const socket = {
  SppType: { SPP_RFCOMM: 0 },
  sppConnect: (_id, _options, callback) => callback(undefined, 1),
  sppCloseClientSocket() {},
  sppWrite() {},
  on() {},
  off() {},
};
export const usbManager = {
  getDevices: () => [],
  hasRight: () => false,
  requestRight: async () => false,
  connectDevice: () => ({}),
  closePipe: () => 0,
  setConfiguration: () => 0,
  claimInterface: () => 0,
  releaseInterface: () => 0,
  setInterface: () => 0,
  usbControlTransfer: async () => 0,
  bulkTransfer: async () => 0,
  UsbTransferFlags: { USB_TRANSFER_SHORT_NOT_OK: 0 },
  UsbEndpointTransferType: { TRANSFER_TYPE_INTERRUPT: 3 },
  UsbTransferStatus: {
    TRANSFER_COMPLETED: 0, TRANSFER_TIMED_OUT: 2, TRANSFER_CANCELED: 3,
    TRANSFER_NO_DEVICE: 5, TRANSFER_OVERFLOW: 6,
  },
};
export const serialManager = { StopBits: { STOPBIT_1: 0, STOPBIT_2: 1 } };
export const wifiManager = { ConnState: { CONNECTED: 4 }, getLinkedInfo: async () => ({ connState: 0 }) };
export const permission = {
  checkAccessTokenSync: () => 0,
  requestPermissionsFromUser: async () => ({ authResults: [0] }),
};
export const abilityAccessCtrl = {
  createAtManager: () => permission,
  GrantStatus: { PERMISSION_GRANTED: 0 },
};
export const native = {
  calls: 0,
  registerHost(dispatch, capabilities) {
    this.calls++;
    this.dispatch = dispatch;
    this.capabilities = capabilities;
  },
  async request(operation, fields = {}, accept = true) {
    const input = {
      operation, timeoutMs: 200, handle: 0, flags: 0, arg0: 0, arg1: 0, arg2: 0, arg3: 0,
      text: '', data: new Uint8Array(0), readLimit: 0, uuid: new Uint8Array(16), ...fields,
    };
    return new Promise((resolve) => this.dispatch(input, (reply) => { resolve(reply); return accept; }));
  },
};
export default native;
