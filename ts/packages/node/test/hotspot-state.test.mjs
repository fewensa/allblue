import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";

const require = createRequire(import.meta.url);
const binding = require("../build/binding.js");
const { WifiStateWatches } = require("../build/hotspot-state.js");

function fixture(t, states) {
  let sampled;
  let consumed;
  let stops = 0;
  const drained = new Promise(resolve => { sampled = resolve; });
  const emitted = new Promise(resolve => { consumed = resolve; });
  t.mock.method(binding, "addon", () => ({
    wifiWatchState: () => ({}),
    wifiStateNext: () => {
      if (states.length) {
        consumed();
        return states.shift();
      }
      sampled();
    },
    wifiStateStop: () => { stops++; },
  }));
  return { session: new WifiStateWatches({}), drained, emitted, stops: () => stops };
}

for (const action of ["close", "abort"]) {
  test("Node " + action + " discards a state before the first read", async t => {
    const { session, drained, stops } = fixture(t, [0]);
    const abort = new AbortController();
    const stream = session.watch({ signal: abort.signal });
    await drained;
    if (action === "close") session.close();
    else abort.abort();
    assert.equal((await stream.getReader().read()).done, true);
    assert.equal(stops(), 1);
  });
}

test("Node drains a buffered confirmed loss before completing", async t => {
  const { session, stops } = fixture(t, [0, 2, null]);
  const stream = session.watch();
  await new Promise(resolve => setTimeout(resolve, 10));
  const reader = stream.getReader();
  assert.deepEqual(await reader.read(), { done: false, value: "connected" });
  assert.deepEqual(await reader.read(), { done: false, value: "lost" });
  assert.equal((await reader.read()).done, true);
  assert.equal(stops(), 1);
});


for (const action of ["close", "abort"]) {
  test("Node " + action + " discards a state after a pending reader releases its lock", async t => {
    const states = [];
    const { session, emitted, stops } = fixture(t, states);
    const abort = new AbortController();
    const stream = session.watch({ signal: abort.signal });
    const first = stream.getReader();
    const abandoned = assert.rejects(first.read(), TypeError);
    await new Promise(resolve => setImmediate(resolve));
    first.releaseLock();
    await abandoned;
    states.push(0);
    await emitted;
    if (action === "close") session.close();
    else abort.abort();
    assert.equal((await stream.getReader().read()).done, true);
    assert.equal(stops(), 1);
  });
}
