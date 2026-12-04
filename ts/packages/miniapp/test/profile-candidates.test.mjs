import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createMiniAppALLBlue, InvalidArgumentError, isBleChannel } from "@allbluex/miniapp";
import { fixture, full } from "./host.mjs";

const vector = JSON.parse(await readFile(new URL("../../../../tests/sdk-contract/fixtures/ble-profile-candidates.json", import.meta.url)));
test("ordered profile candidates resolve the reference pair and pace successful host writes", async t => {
  const f = fixture({ profiles: vector.services });
  const api = createMiniAppALLBlue({ api: f.api });
  const endpoint = { transport: "ble", deviceId: "printer", profileCandidates: vector.candidates };
  await assert.rejects(api.open({ ...endpoint, profileCandidates: [vector.ambiguous] }), InvalidArgumentError);
  const channel = await api.open({ ...endpoint, interChunkDelayMs: 8, overrideChunkSize: 2 });
  t.after(() => channel.close());
  assert.equal(isBleChannel(channel), true);
  assert.deepEqual(await channel.profileInfo(), { serviceUuid: full("fff0"), writeUuid: full("fff1"),
    notifyUuid: full("fff2"), writeWithResponse: false, writeMode: "chunked" });
  const writes = [], times = [];
  f.handlers.writeBLECharacteristicValue = o => {
    times.push(Date.now());
    writes.push([...new Uint8Array(o.value)]);
    assert.equal(o.writeType, "writeNoResponse");
    o.success({});
  };
  await channel.write(Uint8Array.of(1, 2, 3, 4, 5));
  assert.deepEqual(writes, [[1, 2], [3, 4], [5]]);
  assert.ok(times[1] >= times[0] + 8 && times[2] >= times[1] + 8);
  await channel.close();
  const explicit = await api.open({ ...endpoint, profile: "custom", serviceUuid: "fff0", writeUuid: "fff3" });
  t.after(() => explicit.close());
  assert.equal((await explicit.profileInfo()).writeUuid, full("fff3"));
});
