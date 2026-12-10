import assert from "node:assert/strict";
import test from "node:test";
import {
  ALLBlueHidDevice,
  CancelledError,
  HidInvalidArgumentError,
  HidPacketTooBigError,
  HidTimeoutError,
  decodeHidReportFrame,
  encodePrefixedHidReport,
  normalizeFeatureReportPayload,
  openCustomHidLoopback,
} from "../build/index.mjs";
import { ALLBlueHidDevice as WebHidDevice } from "../build/web/index.web.js";

test("Node N-API liballblue_hid loopback supports Report ID 0x00 and 0x02 plus feature reports", async () => {
  await using hid = await openCustomHidLoopback();

  // Unnumbered Report ID 0x00 output -> input roundtrip.
  const payload0 = new Uint8Array([0x11, 0x22, 0x33, 0x44]);
  const written0 = await hid.writeOutputReport(0x00, payload0);
  assert.equal(written0, payload0.length);
  const in0 = await hid.readInputReport(64, { timeoutMs: 2000 });
  assert.equal(in0.reportId, 0x00);
  assert.deepEqual(in0.data, payload0);

  // Numbered Report ID 0x02 output -> input roundtrip.
  const payload2 = new Uint8Array([0xde, 0xad, 0xbe, 0xef, 0x05]);
  const written2 = await hid.writeOutputReport(0x02, payload2);
  assert.equal(written2, payload2.length);
  const in2 = await hid.readInputReport(64, { timeoutMs: 2000 });
  assert.equal(in2.reportId, 0x02);
  assert.deepEqual(in2.data, payload2);

  // Feature reports: unnumbered (0x00) and numbered (0x05).
  const feat0 = new Uint8Array([0x01, 0x02, 0x03]);
  await hid.sendFeatureReport(0x00, feat0);
  assert.deepEqual(await hid.getFeatureReport(0x00, 32), feat0);

  const feat5 = new Uint8Array([0xaa, 0xbb, 0xcc, 0xdd]);
  await hid.sendFeatureReport(0x05, feat5);
  assert.deepEqual(await hid.getFeatureReport(0x05, 32), feat5);

  // Invalid report IDs are rejected before hitting native layer.
  await assert.rejects(() => hid.writeOutputReport(256, payload0), HidInvalidArgumentError);
  await assert.rejects(() => hid.getFeatureReport(-1, 32), HidInvalidArgumentError);

  // Timeout when queue is empty.
  await assert.rejects(() => hid.readInputReport(64, { timeoutMs: 30 }), HidTimeoutError);
});

test("Node HID reports preserve report IDs and cut off previously admitted output", async () => {
  await using hid = await openCustomHidLoopback();
  const payload = new Uint8Array([0x19, 0x37]);
  let submissions = 0;
  const onSubmitted = () => { submissions += 1; };

  // Occupy the native worker pool so cancellation cuts off both queued jobs.
  const reads = Array.from({ length: Number(process.env.UV_THREADPOOL_SIZE) || 4 }, () =>
    assert.rejects(hid.readInputReport(64, { timeoutMs: 100 }), HidTimeoutError),
  );
  const cancelledWrite = assert.rejects(hid.writeOutputReport(0, payload), CancelledError);
  const queuedReport = hid.writeReport(2, payload, { onSubmitted });
  hid.cancelWrites();

  await Promise.all([...reads, cancelledWrite]);
  const cancelled = await queuedReport;
  assert.equal(cancelled.reportId, 2);
  assert.equal(cancelled.outcome, "cancelled");
  assert.equal(cancelled.confirmedBytes, 0);
  assert.equal(cancelled.submittedUnknownBytes, 0);
  assert.equal(cancelled.unsubmittedBytes, payload.length);
  assert.ok(cancelled.error instanceof CancelledError);

  assert.deepEqual(await hid.writeReport(3, payload, { onSubmitted }), {
    reportId: 3,
    outcome: "success",
    confirmation: "driverAccepted",
    confirmedBytes: payload.length,
    submittedUnknownBytes: 0,
    unsubmittedBytes: 0,
    observesSubmission: false,
  });
  assert.equal(submissions, 0);
  assert.deepEqual(await hid.readInputReport(64, { timeoutMs: 2000 }), { reportId: 3, data: payload });
});

test("Node N-API liballblue_hid Broadcast-Tee isolates watchInputReports from clearReadBuffer", async () => {
  await using hid = await openCustomHidLoopback();

  const watched = [];
  const ac = new AbortController();
  const reader = hid.watchInputReports({ signal: ac.signal }).getReader();
  const pump = (async () => {
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        watched.push(value);
      }
    } catch {
      // Expected abort.
    }
  })();

  await hid.writeOutputReport(0x00, new Uint8Array([0x01, 0x02]));
  await hid.clearReadBuffer();
  await hid.writeOutputReport(0x02, new Uint8Array([0x09, 0x0a, 0x0b]));

  const pulled = await hid.readInputReport(64, { timeoutMs: 2000 });
  assert.equal(pulled.reportId, 0x02);
  assert.deepEqual(pulled.data, new Uint8Array([0x09, 0x0a, 0x0b]));

  // Wait briefly for TSFN delivery of both watched reports.
  const start = Date.now();
  while (watched.length < 2 && Date.now() - start < 2000) {
    await new Promise(r => setTimeout(r, 10));
  }
  ac.abort();
  await pump;

  assert.equal(watched.length, 2);
  assert.equal(watched[0].reportId, 0x00);
  assert.deepEqual(watched[0].data, new Uint8Array([0x01, 0x02]));
  assert.equal(watched[1].reportId, 0x02);
  assert.deepEqual(watched[1].data, new Uint8Array([0x09, 0x0a, 0x0b]));
});

test("Node N-API ALLBlueHidDevice.devices() enumerates cleanly without hardware", async () => {
  const list = await ALLBlueHidDevice.devices();
  assert.ok(Array.isArray(list));
});

test("HID framing helpers and WebHID driver enforce Report ID 0x00 vs 0x01..0xFF semantics", async () => {
  assert.deepEqual(
    normalizeFeatureReportPayload(0x00, new Uint8Array([0x10, 0x20]), 8),
    new Uint8Array([0x10, 0x20]),
  );
  assert.deepEqual(
    normalizeFeatureReportPayload(0x05, new Uint8Array([0x05, 0xaa, 0xbb]), 8),
    new Uint8Array([0xaa, 0xbb]),
  );
  assert.throws(
    () => normalizeFeatureReportPayload(0x05, new Uint8Array([0x05, 1, 2, 3, 4]), 2),
    HidPacketTooBigError,
  );
  assert.deepEqual(encodePrefixedHidReport(0x00, new Uint8Array([7, 8])), new Uint8Array([7, 8]));
  assert.deepEqual(encodePrefixedHidReport(0x02, new Uint8Array([7, 8])), new Uint8Array([2, 7, 8]));
  assert.deepEqual(decodeHidReportFrame(new Uint8Array([2, 7, 8]), true), {
    reportId: 2,
    data: new Uint8Array([7, 8]),
  });

  // Exercise WebHID driver end-to-end with a spec-compliant mock navigator.hid.
  const features = new Map();
  const listeners = new Set();
  let heldOutput;
  const mockDevice = {
    opened: false,
    vendorId: 0x1209,
    productId: 0x1401,
    productName: "Mock WebHID\0\0",
    collections: [{ usagePage: 0xff00, usage: 0x01, inputReports: [], outputReports: [], featureReports: [] }],
    async open() {
      this.opened = true;
    },
    async close() {
      this.opened = false;
    },
    async sendReport(reportId, data) {
      if (heldOutput) await heldOutput;
      const bytes = new Uint8Array(data instanceof ArrayBuffer ? data : data.buffer);
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      for (const fn of listeners) {
        fn({ device: this, reportId, data: view });
      }
    },
    async sendFeatureReport(reportId, data) {
      const bytes = new Uint8Array(data instanceof ArrayBuffer ? data : data.buffer);
      features.set(reportId, new Uint8Array(bytes));
    },
    async receiveFeatureReport(reportId) {
      const payload = features.get(reportId) ?? new Uint8Array(0);
      // WebHID prepends reportId for numbered reports (1..255), verbatim for 0x00.
      const wire = encodePrefixedHidReport(reportId, payload);
      return new DataView(wire.buffer, wire.byteOffset, wire.byteLength);
    },
    addEventListener(type, fn) {
      if (type === "inputreport") listeners.add(fn);
    },
    removeEventListener(type, fn) {
      if (type === "inputreport") listeners.delete(fn);
    },
  };

  const prevNavigator = globalThis.navigator;
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: {
      hid: {
        async getDevices() {
          return [mockDevice];
        },
        async requestDevice() {
          return [mockDevice];
        },
      },
    },
  });

  try {
    const devs = await WebHidDevice.devices(info => info.vid === 0x1209 && info.usagePage === 0xff00);
    assert.equal(devs.length, 1);
    assert.equal(devs[0].product, "Mock WebHID");
    await using hid = await WebHidDevice.open(devs[0]);

    const seen = [];
    const ac = new AbortController();
    const reader = hid.watchInputReports({ signal: ac.signal }).getReader();
    const watchTask = (async () => {
      try {
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          seen.push(value);
        }
      } catch {
        // Expected abort.
      }
    })();

    await hid.writeOutputReport(0x00, new Uint8Array([0x41, 0x42]));
    await hid.clearReadBuffer();
    await hid.writeOutputReport(0x02, new Uint8Array([0x51, 0x52, 0x53]));

    const pulled = await hid.readInputReport(64, { timeoutMs: 1000 });
    assert.equal(pulled.reportId, 0x02);
    assert.deepEqual(pulled.data, new Uint8Array([0x51, 0x52, 0x53]));

    await hid.sendFeatureReport(0x00, new Uint8Array([0x01, 0x02]));
    assert.deepEqual(await hid.getFeatureReport(0x00, 32), new Uint8Array([0x01, 0x02]));
    await hid.sendFeatureReport(0x05, new Uint8Array([0xaa, 0xbb]));
    assert.deepEqual(await hid.getFeatureReport(0x05, 32), new Uint8Array([0xaa, 0xbb]));

    ac.abort();
    await watchTask;
    assert.equal(seen.length, 2);
    assert.equal(seen[0].reportId, 0x00);
    assert.equal(seen[1].reportId, 0x02);

    const payload = new Uint8Array([0x62, 0x63]);
    const hostWrite = Promise.withResolvers();
    heldOutput = hostWrite.promise;
    let submissions = 0;
    const onSubmitted = () => { submissions += 1; };
    const active = hid.writeReport(3, payload, { onSubmitted });
    await Promise.resolve();
    const queued = hid.writeReport(4, payload, { onSubmitted });
    const queuedWrite = assert.rejects(hid.writeOutputReport(0, payload), CancelledError);
    hid.cancelWrites();

    const skipped = await queued;
    await queuedWrite;
    assert.equal(skipped.reportId, 4);
    assert.equal(skipped.outcome, "cancelled");
    assert.equal(skipped.confirmedBytes, 0);
    assert.equal(skipped.unsubmittedBytes, payload.length);
    await hid.sendFeatureReport(0, payload);
    assert.deepEqual(await hid.getFeatureReport(0, 32), payload);

    const mutable = Uint8Array.of(0x71);
    const next = hid.writeOutputReport(0, mutable);
    mutable[0] = 0xff;
    heldOutput = undefined;
    hostWrite.resolve();
    const accepted = await active;
    assert.equal(accepted.reportId, 3);
    assert.equal(accepted.outcome, "cancelled");
    assert.equal(accepted.confirmation, "driverAccepted");
    assert.equal(accepted.confirmedBytes, payload.length);
    assert.equal(accepted.submittedUnknownBytes, 0);
    assert.equal(accepted.unsubmittedBytes, 0);
    assert.equal(accepted.observesSubmission, false);
    assert.deepEqual(await hid.readInputReport(64, { timeoutMs: 1000 }), { reportId: 3, data: payload });

    assert.equal(await next, 1);
    assert.deepEqual(await hid.readInputReport(64, { timeoutMs: 1000 }), { reportId: 0, data: Uint8Array.of(0x71) });

    const fresh = await hid.writeReport(5, payload, { onSubmitted });
    assert.equal(fresh.outcome, "success");
    assert.equal(fresh.confirmedBytes, payload.length);
    assert.equal(submissions, 0);
    assert.deepEqual(await hid.readInputReport(64, { timeoutMs: 1000 }), { reportId: 5, data: payload });
  } finally {
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: prevNavigator,
    });
  }
});
