import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { sdk } from "./sdk.mjs";
import { bytes, compare } from "./web-peer.mjs";

async function status(action, code, variant) {
  if (code === 0) return await action();
  await assert.rejects(action, error => {
    assert.equal(error.status, code);
    assert.ok(error.message);
    if (variant) assert.equal(error.name, (variant === "InvalidArg" ? "InvalidArgument" : variant) + "Error");
    return true;
  });
}
async function next(reader) {
  const packet = await reader.read();
  assert.equal(packet.done, false);
  return packet.value;
}

class Fixture {
  watchers = new Map();
  constructor(api) { this.api = api; }
  async execute(op, a) {
    const n = Number(a[0]), m = Number(a[1]);
    const ch = this.ch, hid = this.hid;
    const start = performance.now();
    switch (op) {
      case "OPEN_CHANNEL": case "OPEN_CHANNEL_WITHOUT_FF03":
        [this.peer, this.ch] = await this.api.channel(n, m, Number(a[2]), op.endsWith("FF03")); break;
      case "OPEN_HID": [this.peer, this.hid] = await this.api.hid(n); break;
      case "WATCH_OPEN": this.watchers.set(n, ch.watch().getReader()); break;
      case "WATCH_CLOSE": await this.watchers.get(n).cancel(); this.watchers.delete(n); break;
      case "ASSERT_WATCH_NEXT": compare(await next(this.watchers.get(n)), a[1]); break;
      case "WATCH_STATE_OPEN": this.states = ch.watchState().getReader(); break;
      case "ASSERT_DISCONNECTED_EVENT": while (await next(this.states) !== "disconnected") {} break;
      case "CLEAR_READ_BUFFER": await ch.clearReadBuffer(); break;
      case "ASSERT_TRY_READ": compare(await ch.tryRead(n), a[1]); break;
      case "ASSERT_READ": case "ASSERT_READ_EXACT":
        compare(await ch[op === "ASSERT_READ" ? "read" : "readExact"](n, { timeoutMs: m }), a[2]); break;
      case "ASSERT_READ_STATUS": case "ASSERT_EXACT_STATUS":
        await status(() => ch[op === "ASSERT_READ_STATUS" ? "read" : "readExact"](n, { timeoutMs: m }), Number(a[2])); break;
      case "ASSERT_WRITE": case "ASSERT_WRITE_ERROR":
        await status(() => ch.write(bytes(a[0])), Number(a.at(-1)), op.endsWith("ERROR") ? a[1] : undefined); break;
      case "ASSERT_CANCEL_PENDING": {
        const ac = new AbortController();
        const read = ch.readExact(1, { timeoutMs: 2000, signal: ac.signal });
        let settled = false;
        read.then(() => { settled = true; }, () => { settled = true; });
        await delay(n); assert.equal(settled, false);
        const cancel = performance.now();
        ac.abort();
        await assert.rejects(read, error => error === ac.signal.reason);
        assert.ok(performance.now() - cancel < 250);
        break;
      }
      case "SET_CUSTOM_FLOW":
        await ch.setCustomFlow({ initialCredits: n, ...(m ? { initialMtu: m } : {}), parsePacket: p =>
          ({ creditDelta: p[0] ?? 0, newMtu: p.length >= 3 ? p[1] | p[2] << 8 : 0 }) }); break;
      case "UNSET_CUSTOM_FLOW": await ch.setCustomFlow(null); break;
      case "ASSERT_CLOSE": await ch.close(); break;
      case "SCHEDULE_CLOSE": this.closing = delay(n).then(() => ch.close()); break;
      case "ASSERT_WIFI_BAND": assert.equal(this.api.wifiBandFromFrequencyMhz(n), a[1]); break;
      case "ASSERT_NET_TRANSPORT": assert.equal(this.api.transports.net, n); break;
      case "ASSERT_ELAPSED": assert.ok(this.elapsed >= n && this.elapsed < m, "Elapsed ms: " + this.elapsed); break;
      case "HID_OUTPUT": await hid.writeOutputReport(n, bytes(a[1])); break;
      case "HID_SEND_FEATURE": await hid.sendFeatureReport(n, bytes(a[1])); break;
      case "ASSERT_FEATURE": compare(await hid.getFeatureReport(n, 4096), a[1]); break;
      case "ASSERT_FEATURE_STATUS": await status(() => hid.getFeatureReport(n, 4096), m); break;
      case "HID_WATCH": this.reports = hid.watchInputReports().getReader(); break;
      case "ASSERT_INPUT": case "ASSERT_HID_WATCH": {
        const report = op === "ASSERT_INPUT" ? await hid.readInputReport(n, { timeoutMs: 1000 }) : await next(this.reports);
        assert.equal(report.reportId, Number(a.at(-2))); compare(report.data, a.at(-1)); break;
      }
      case "ASSERT_INPUT_STATUS": await status(() => hid.readInputReport(n, { timeoutMs: m }), Number(a[2])); break;
      case "HID_CLEAR": await hid.clearReadBuffer(); break;
      case "HID_CLOSE": await hid.close(); break;
      default: await this.peer.control(op, a);
    }
    this.elapsed = performance.now() - start;
  }
  async finish() {
    await this.closing;
    this.peer.call?.("join");
    for (const w of this.watchers.values()) await w.cancel();
    await this.states?.cancel(); await this.reports?.cancel();
    await this.ch?.close(); await this.hid?.close();
    this.peer.call?.("free");
  }
}

const [mode, path] = process.argv.slice(2);
const api = await sdk(mode);
let fixture, name, count;
for (const line of (await readFile(path, "utf8")).trim().split("\n")) {
  const [op, ...a] = line.split(" ");
  if (op === "CASE") {
    assert.equal(fixture, undefined);
    fixture = new Fixture(api); name = a[0]; count = 0;
  } else if (op === "END_CASE") {
    await fixture.finish(); fixture = undefined;
    console.log(`CONTRACT_PASS ${mode} ${name} ${count}`);
  } else {
    const timeout = setTimeout(() => { throw new Error(name + ": timed out at " + line); }, 5000);
    try { await fixture.execute(op, a); } catch (error) { throw new Error(name + ": " + line, { cause: error }); }
    finally { clearTimeout(timeout); }
    if (op.startsWith("ASSERT_")) count++;
  }
}
assert.equal(fixture, undefined);
