const assert = require('node:assert/strict');
const test = require('node:test');
const { sdkModule } = require('./mock.cjs');
const sdk = sdkModule('Public');
const wire = sdkModule('Wire');
const { NativeStatusError, nativeCall } = sdkModule('Native');

test('canonical wire discriminants match all public values and documented fallbacks', () => {
  ['all', 'ble', 'classic', 'usb', 'serial', 'net'].forEach((value, code) => {
    assert.equal(wire.transportCode(value), code);
    assert.equal(wire.transportFromCode(code), code ? value : undefined);
  });
  [['default', 0], ['single-packet', 1], ['chunked', 2], ['ivt-ff03', 3], ['custom-flow', 1000]]
    .forEach(([value, code]) => assert.equal(wire.writeModeCode(value), code));
  [['auto', 0], ['ivt-ff00', 1], ['fsc-uart', 2], ['custom', 1000]]
    .forEach(([value, code]) => assert.equal(wire.bleProfileCode(value), code));
  ['connecting', 'connected', 'disconnecting', 'disconnected'].forEach((value, code) =>
    assert.equal(wire.connectionStateFromCode(code), value));
  [undefined, 'localClose', 'deviceRemoved', 'bluetoothLinkLost', 'networkLost',
    'peerClosed', 'transportError', 'unknown'].forEach((value, code) =>
    assert.equal(wire.disconnectKindFromCode(code), value));
  ['unknown', 'usb', 'bluetooth', 'ble-hogp'].forEach((value, code) =>
    assert.equal(wire.hidBusFromCode(code), value));
  ['ready', 'permissionNeeded', 'selectionNeeded', 'pairingNeeded', 'poweredOff', 'denied', 'unsupported',
    'requiresOperation', 'unknown', 'cancelled', 'timeout', 'missingConfiguration', 'unavailable']
    .forEach((value, code) => assert.equal(wire.accessStatusFromCode(code), value));
  ['success', 'failure', 'cancelled'].forEach((value, code) => assert.equal(wire.writeOutcomeFromCode(code), value));
  ['driverAccepted', 'osAccepted', 'peerAcknowledged'].forEach((value, code) =>
    assert.equal(wire.writeConfirmationFromCode(code), value));
  assert.equal(wire.connectionStateFromCode(99), 'disconnected');
  assert.equal(wire.disconnectKindFromCode(99), 'unknown');
  assert.equal(wire.hidBusFromCode(99), 'unknown');
  assert.equal(wire.accessStatusFromCode(99), 'unknown');
  assert.equal(wire.writeOutcomeFromCode(99), 'failure');
  assert.equal(wire.writeConfirmationFromCode(99), 'driverAccepted');
});

test('every native error maps to the canonical class and keeps its status and message', async () => {
  const names = ['InvalidArgument', 'NotFound', 'Permission', 'Timeout', 'Disconnected',
    'PacketTooBig', 'Unsupported', 'Busy', 'Io', 'Internal', 'Cancelled'];
  for (const [index, name] of names.entries()) {
    const status = -index - 1;
    const failure = new NativeStatusError(status, 'failure');
    for (const hid of [false, true]) {
      const expected = (hid && name !== 'Cancelled' ? 'Hid' : '') + name + 'Error';
      await assert.rejects(nativeCall(() => Promise.reject(failure), hid), error => {
        assert.ok(error instanceof sdk[expected]);
        assert.equal(error.status, status);
        assert.equal(error.name, expected);
        assert.equal(error.message, 'failure');
        return true;
      });
    }
  }
  assert.equal(sdk.errorFromStatus(-127, 'extension').status, -127);
  assert.equal(sdk.hidErrorFromStatus(-127, 'extension').status, -127);
});
