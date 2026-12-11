import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

function source(name) {
  return readFileSync(new URL(`../src/main/ets/${name}.ets`, import.meta.url), 'utf8');
}

// These checks cover the ArkTS diagnostics in the Metaprint build. Node's
// TypeScript loader strips types and does not implement these rules.
test('ArkTS queues use BridgeError for cross-bridge failures', () => {
  for (const name of ['EventQueue', 'SerialQueue']) {
    assert.doesNotMatch(source(name), /\b(?:error|terminal)\??:\s*Error\b/, name);
  }
  assert.match(source('EventQueue'), /\bclass ScanComplete extends BridgeError\b/);
});

test('ArkTS bridges use typed rethrows and API 24 BLE state fields', () => {
  for (const name of ['AllblueBleBridge', 'AllblueOhosHost', 'AllblueSerialBridge', 'AllblueUsbBridge']) {
    assert.doesNotMatch(source(name), /\bthrow\s+error\s*;/, name);
  }
  assert.doesNotMatch(source('AllblueBleBridge'), /\breasonMessage\b/);
});

test('ArkTS serial uses a typed adapter and keeps the SDK value import lazy', () => {
  const bridge = source('AllblueSerialBridge');
  assert.doesNotMatch(bridge, /\btypeof\s+serialManager\b|\bmodule\.default\b/);
  assert.doesNotMatch(bridge, /\bimport\s*\{[^}]*\bserialManager\b[^}]*\}/);
});
