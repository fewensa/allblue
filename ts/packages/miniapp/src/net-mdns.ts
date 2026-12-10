import { BusyError, deviceText, InvalidArgumentError, netDevice, UnsupportedError, type NetDevice } from "@allbluex/core";
import { invoke, netError } from "./host-call.js";
import type { LocalService, MiniAppNetApi } from "./net-host.js";
import { bounded } from "./wait.js";

type Browser = MiniAppNetApi & Required<Pick<MiniAppNetApi,
  "startLocalServiceDiscovery" | "stopLocalServiceDiscovery" | "onLocalServiceFound" |
  "offLocalServiceFound" | "onLocalServiceDiscoveryStop" | "offLocalServiceDiscoveryStop">>;

export function supportsLocalDiscovery(api: MiniAppNetApi): api is Browser {
  return !!(api.startLocalServiceDiscovery && api.stopLocalServiceDiscovery &&
    api.onLocalServiceFound && api.offLocalServiceFound &&
    api.onLocalServiceDiscoveryStop && api.offLocalServiceDiscoveryStop &&
    api.canIUse?.("startLocalServiceDiscovery") !== false);
}

function serviceType(value: string) {
  return value.trim().replace(/(?:\.local)?\.$|\.local$/i, "").toLowerCase();
}

const pending = new WeakMap<MiniAppNetApi, Promise<void>>();

export function browseLocalServices(api: MiniAppNetApi, types: readonly string[], signal: AbortSignal,
  publish: (result: NetDevice) => void, began: () => void): Promise<void> {
  if (!supportsLocalDiscovery(api)) throw new UnsupportedError("MiniApp host has no DNS-SD browser");
  const services = new Set(types.map(value => serviceType(value)));
  if ([...services].some(type => !/^_[a-z0-9][a-z0-9-]*\._(?:tcp|udp)$/.test(type))) {
    throw new InvalidArgumentError("Expected a DNS-SD service type such as _printer._tcp");
  }
  // The host permits one active scan across all SDK consumers of this adapter.
  const scan = (pending.get(api) ?? Promise.resolve()).then(async () => {
    for (const service of services) {
      if (signal.aborted) break;
      await browseType(api, service, signal, publish, began);
    }
  });
  const settlement = scan.catch(() => {});
  pending.set(api, settlement);
  return scan.finally(() => {
    if (pending.get(api) === settlement) pending.delete(api);
  });
}

async function browseType(api: Browser, type: string, signal: AbortSignal,
  publish: (result: NetDevice) => void, began: () => void) {
  let active = true;
  let owned = false;
  let naturallyStopped = false;
  let listeningFound = false;
  let listeningStopped = false;
  let complete!: () => void;
  const end = new Promise<void>(resolve => { complete = resolve; });
  const stopped = () => { naturallyStopped = true; active = false; complete(); };
  const abort = () => { active = false; complete(); detach(); };
  const found = ({ ip, port, serviceName, serviceType: observed }: LocalService) => {
    if (!active || !ip?.trim() || ip.includes("\0") || !serviceName || !observed ||
      serviceType(observed) !== type || !Number.isInteger(port) || port < 1 || port > 65535) return;
    const protocol = type.endsWith("._tcp") ? "tcp" : "udp";
    const name = deviceText(serviceName);
    const result = netDevice({ kind: "net", host: ip, port, protocol,
      serviceType: type, ...(name !== undefined && { serviceInstanceName: name }),
      rawProbeResponse: new Uint8Array() });
    publish({ ...result, id: JSON.stringify([type, serviceName, ip, port]) });
  };
  function detach() {
    if (listeningFound) api.offLocalServiceFound(found);
    if (listeningStopped) api.offLocalServiceDiscoveryStop(stopped);
    listeningFound = listeningStopped = false;
  }
  signal.addEventListener("abort", abort);
  try {
    api.onLocalServiceFound(found);
    listeningFound = true;
    api.onLocalServiceDiscoveryStop(stopped);
    listeningStopped = true;
    await invoke((success, fail) => api.startLocalServiceDiscovery({ serviceType: type, success, fail }), error => {
      const failure = netError(error);
      return /scan task already exist/i.test(failure.message) ? new BusyError(failure.message) : failure;
    });
    owned = true;
    if (active) began();
    await bounded(() => end, undefined, Date.now() + 31_000);
  } finally {
    active = false;
    signal.removeEventListener("abort", abort);
    try {
      if (owned && !naturallyStopped) {
        await bounded(() => invoke((success, fail) => api.stopLocalServiceDiscovery({ success, fail }),
          netError), undefined, Date.now() + 2_000);
      }
    } finally {
      detach();
    }
  }
}
