import assert from "node:assert/strict";
import test from "node:test";
import { createMiniAppALLBlue, BusyError, UnsupportedError } from "../build/index.mjs";
import { bytes, fixture, message, tick } from "./net-host.mjs";

function host() {
  const found = new Set(), stopped = new Set(), starts = [];
  let stops = 0;
  const api = {
    startLocalServiceDiscovery: request => starts.push(request),
    stopLocalServiceDiscovery({ success }) {
      stops++;
      for (const listener of stopped) listener();
      success({});
    },
    onLocalServiceFound: listener => found.add(listener),
    offLocalServiceFound: listener => found.delete(listener),
    onLocalServiceDiscoveryStop: listener => stopped.add(listener),
    offLocalServiceDiscoveryStop: listener => stopped.delete(listener),
  };
  return {
    api, starts, found, stopped,
    emit: (service = {}) => {
      for (const listener of found) listener({
        ip: "192.168.4.10", port: 9100, serviceName: "Printer", serviceType: "_printer._tcp.local.", ...service,
      });
    },
    finish: () => { for (const listener of stopped) listener(); },
    get stops() { return stops; },
  };
}

test("MiniApp converts resolved DNS-SD services without inventing fields", async () => {
  const use = host();
  const blue = createMiniAppALLBlue({ api: use.api });
  const reader = blue.discover({ transport: "net",
    net: { mdnsServiceTypes: ["_printer._tcp", "_status._udp", "_printer._tcp.local."] },
  }).getReader();
  await tick();
  assert.equal(blue.isDiscovering("net"), false);
  assert.deepEqual(use.starts.map(({ serviceType }) => serviceType), ["_printer._tcp"]);
  use.starts[0].success({});
  await tick();
  assert.equal(blue.isDiscovering("net"), true);
  use.emit({ ip: "" });
  use.emit({ serviceType: "_other._tcp" });
  use.emit();
  use.emit();
  const device = (await reader.read()).value;
  assert.equal(device.name, "Printer");
  assert.equal(device.detail.hostname, undefined);
  assert.equal(device.detail.txtRecords, undefined);
  assert.equal(device.detail.bind, undefined);
  assert.deepEqual(device.toEndpoint(), { transport: "net", protocol: "tcp", host: "192.168.4.10", port: 9100 });
  const [late] = use.found;
  use.finish();
  await tick();
  assert.equal(use.starts[1].serviceType, "_status._udp");
  use.starts[1].success({});
  late({ ip: "192.168.4.11", port: 9100, serviceName: "Late", serviceType: "_printer._tcp" });
  use.emit({ serviceType: "_status._udp", port: 30301 });
  const udp = (await reader.read()).value;
  assert.deepEqual(udp.toEndpoint(), { transport: "net", protocol: "udp", remoteHost: "192.168.4.10", remotePort: 30301 });
  use.finish();
  assert.equal((await reader.read()).done, true);
  assert.equal(blue.isDiscovering("net"), false);
  assert.equal(use.found.size + use.stopped.size, 0);
  assert.equal(use.stops, 0);
});

test("cancelled startup stops only the scan that later acknowledges", async () => {
  const use = host();
  const blue = createMiniAppALLBlue({ api: use.api });
  const scan = () => blue.discover({ transport: "net", net: { mdnsServiceTypes: ["_printer._tcp"] } }).getReader();
  const first = scan();
  const queued = scan();
  const replacement = scan();
  await tick();
  assert.equal(use.starts.length, 1);
  await queued.cancel();
  await first.cancel();
  assert.equal(use.stops, 0);
  assert.equal(use.found.size + use.stopped.size, 0);
  use.starts[0].success({});
  await tick();
  assert.equal(use.stops, 1);
  assert.equal(use.starts.length, 2);
  use.starts[1].success({});
  await tick();
  use.emit();
  assert.equal((await replacement.read()).value.name, "Printer");
  await replacement.cancel();
  await tick();
  assert.equal(use.stops, 2);
  assert.equal(use.found.size + use.stopped.size, 0);
});

test("UDP acceptance leaves the DNS-SD browser running", async () => {
  const use = host();
  const { api, udp } = fixture();
  Object.assign(api, use.api);
  const blue = createMiniAppALLBlue({ api });
  const reader = blue.discover({
    transport: "net",
    net: { mdnsServiceTypes: ["_printer._tcp"], stopUdpOnFirstMatch: true,
      udpProbes: [{ target: "192.168.4.10", port: 4040, payload: bytes(42) }] },
  }).getReader();
  await tick();
  use.starts[0].success({});
  udp[0].emit("Message", { ...message(42), remoteInfo: { address: "192.168.4.10", port: 4040 } });
  assert.equal((await reader.read()).value.detail.protocol, "udp");
  assert.equal(udp[0].closes, 1);
  assert.equal(blue.isDiscovering("net"), true);
  use.emit();
  assert.equal((await reader.read()).value.detail.serviceInstanceName, "Printer");
  await reader.cancel();
  await tick();
  assert.equal(blue.isDiscovering("net"), false);
  assert.equal(use.stops, 1);
});

test("MiniApp reports unavailable or externally busy DNS-SD hosts", async () => {
  const options = { transport: "net", net: { mdnsServiceTypes: ["_printer._tcp"] } };
  const unavailable = createMiniAppALLBlue({ api: {} }).discover(options).getReader();
  await assert.rejects(unavailable.read(), UnsupportedError);
  const use = host();
  const reader = createMiniAppALLBlue({ api: use.api }).discover(options).getReader();
  await tick();
  use.starts[0].fail({ errMsg: "startLocalServiceDiscovery:fail scan task already exist" });
  await assert.rejects(reader.read(), BusyError);
  assert.equal(use.stops, 0);
  assert.equal(use.found.size + use.stopped.size, 0);
});
