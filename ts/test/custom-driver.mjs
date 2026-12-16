import assert from "node:assert/strict";
import test from "node:test";

function fixture(overrides = {}) {
  const calls = [];
  let sink;
  const driver = {
    maxPacketSize: 64,
    attach(value) { sink = value; calls.push("attach"); },
    detach(value) { assert.equal(value, sink); calls.push("detach"); },
    writePacket(data, control) {
      control.submitted();
      sink.push(data);
      return data.length;
    },
    close() { calls.push("driver close"); },
    ...overrides,
  };
  return { calls, driver, get sink() { return sink; } };
}

export function testCustomDriver(ALLBlue, isBleChannel) {
  test("channel close and abort cancel custom MTU sources exactly once", { timeout: 5000 }, async () => {
    let cancelled = 0;
    const { driver } = fixture({ gatt: {
      watchMtu() { return new ReadableStream({ cancel() { cancelled++; } }); },
    } });
    const channel = await ALLBlue.open({ transport: "custom", driver });
    const ac = new AbortController();
    const first = channel.watchMtu({ signal: ac.signal }).getReader();
    const second = channel.watchMtu().getReader();
    const pending = [first.read(), second.read()];
    ac.abort();
    await channel.close();
    for (const result of await Promise.all(pending)) assert.equal(result.done, true);
    assert.equal(cancelled, 2);
  });

  test("normal open borrows a datagram driver and keeps write and terminal evidence", { timeout: 5000 }, async () => {
    const external = fixture();
    const channel = await ALLBlue.open({
      transport: "custom", driver: external.driver, framing: "datagram", observesSubmission: true,
    });
    try {
      assert.equal(isBleChannel(channel), false);
      const packets = channel.watchPackets().getReader();
      const states = channel.watchState().getReader();
      assert.equal((await states.read()).value, "connected");
      const expected = [Uint8Array.of(1, 0, 3), Uint8Array.of(4, 5), new Uint8Array()];
      for (const data of expected) {
        const order = [];
        const report = await channel.writeReport(data, { onSubmitted: () => order.push("submitted") });
        order.push("result");
        assert.deepEqual(order, ["submitted", "result"]);
        assert.equal(report.outcome, "success");
        assert.equal(report.confirmedBytes, data.length);
        assert.deepEqual((await packets.read()).value.data, data);
      }
      for (const data of expected) assert.deepEqual(await channel.read(), data);
      external.sink.disconnect({ kind: "networkLost" });
      assert.equal((await states.read()).value, "disconnected");
      assert.equal(channel.disconnectReason?.kind, "networkLost");
      assert.equal((await packets.read()).done, true);
      await channel.close();
      external.sink.push(Uint8Array.of(99));
      external.sink.disconnect({ kind: "transportError" });
      assert.deepEqual(external.calls, ["attach", "detach"]);
      assert.equal(channel.disconnectReason?.kind, "networkLost");
    } finally { await channel.close(); }
  });

  test("failed and late transferred attachments close exactly once", { timeout: 5000 }, async () => {
    const failed = [];
    await assert.rejects(ALLBlue.open({
      transport: "custom", ownership: "transferred", driver: {
        maxPacketSize: 64, writePacket: () => 0,
        attach() { failed.push("attach"); throw new Error("failed attach"); },
        detach() { failed.push("detach"); }, close() { failed.push("close"); },
      },
    }, { retry: { maxAttempts: 2, delayMs: 0, timeoutMs: 1000 } }), /failed attach/);
    assert.deepEqual(failed, ["attach", "detach", "close"]);

    const entered = Promise.withResolvers();
    const release = Promise.withResolvers();
    const closed = Promise.withResolvers();
    const late = [];
    const controller = new AbortController();
    const opening = ALLBlue.open({
      transport: "custom", ownership: "transferred", driver: {
        maxPacketSize: 64, writePacket: () => 0,
        async attach() { late.push("attach"); entered.resolve(); await release.promise; },
        detach() { late.push("detach"); }, close() { late.push("close"); closed.resolve(); },
      },
    }, { signal: controller.signal });
    await entered.promise;
    controller.abort();
    await assert.rejects(opening, { name: "AbortError" });
    assert.deepEqual(late, ["attach"]);
    release.resolve();
    await closed.promise;
    assert.deepEqual(late, ["attach", "detach", "close"]);
  });

  test("typed vendor GATT and partial cancellation use the common channel", { timeout: 5000 }, async () => {
    const entered = Promise.withResolvers();
    const release = Promise.withResolvers();
    const frames = [];
    const external = fixture({
      maxPacketSize: 2,
      gatt: {
        async readCharacteristic(id) { assert.equal(id, "ff02"); return Uint8Array.of(0, 7, 9); },
        async profileInfo() { return { serviceUuid: "ff00", writeUuid: "ff02", writeWithResponse: true, writeMode: "chunked" }; },
        async mtu() { return { attMtu: 65, effectivePayload: 62 }; },
      },
      async writePacket(data, control, target) {
        frames.push([...data]);
        control.submitted();
        if (frames.length === 2) {
          assert.equal(target.characteristicUuid, "ff02");
          entered.resolve();
          await release.promise;
          return { confirmedBytes: 0, deliveryUnknown: true, error: control.signal.reason };
        }
        return data.length;
      },
    });
    const channel = await ALLBlue.open({ transport: "custom", driver: external.driver, observesSubmission: true });
    try {
      assert.equal(isBleChannel(channel), true);
      assert.equal((await channel.profileInfo()).writeUuid, "ff02");
      assert.deepEqual(await channel.readCharacteristic("ff02"), Uint8Array.of(0, 7, 9));
      assert.equal((await channel.mtu()).effectivePayload, 62);
      assert.throws(() => channel.watchMtu(), /does not observe MTU/);
      const writing = channel.writeReport(Uint8Array.of(1, 2, 3, 4, 5, 6), {
        characteristicUuid: "ff02", onSubmitted: () => assert.fail("Unsent suffix was reported submitted"),
      });
      await entered.promise;
      const queued = channel.writeReport(Uint8Array.of(99));
      channel.cancelWrites();
      const skipped = await queued;
      assert.equal(skipped.outcome, "cancelled");
      assert.equal(skipped.unsubmittedBytes, 1);
      release.resolve();
      const old = await writing;
      assert.equal(old.outcome, "cancelled");
      assert.equal(old.confirmedBytes, 2);
      assert.equal(old.submittedUnknownBytes, 2);
      assert.equal(old.unsubmittedBytes, 2);
      assert.equal((await channel.writeReport(Uint8Array.of(8))).outcome, "success");
      assert.deepEqual(frames, [[1, 2], [3, 4], [8]]);
    } finally { release.resolve(); await channel.close(); }
  });
}
