import { unsupportedAccessories } from "@allbluex/core";
import { miniAppAccess, requireSocketAccess } from "./access.js";
import { openWithRetry, openCustomEndpoint, type OpenOptions, UnsupportedError, type ALLBlueChannel, type CustomEndpoint,
  type ALLBlueDevice as CoreDevice, type DeviceOptions as CoreOptions } from "@allbluex/core";
import { discoveryState } from "./discovery-state.js";
import { bleState } from "./ble-state.js";
import { type MiniAppBleChannel, type MiniAppBleEndpoint } from "./channel.js";
import { devices, discover } from "./discovery.js";
import { host, type MiniAppConfig } from "./host.js";
import { HotspotOpen } from "./hotspot-lease.js";
import { openBle } from "./ble-open.js";
import { retryableConnect } from "./connect-errors.js";
import { MiniAppTcpDriver, MiniAppUdpDriver } from "./net-sockets.js";
import { interfaces } from "./interfaces.js";
import { discoverNet } from "./net-discovery.js";
import type { ALLBlueDevice, DeviceOptions, Endpoint, NetDevice, NetDeviceOptions, TcpEndpoint, UdpEndpoint } from "./net-types.js";

function namespace(config: () => MiniAppConfig) {
  function open(ep: MiniAppBleEndpoint, options?: OpenOptions): Promise<MiniAppBleChannel>;
  function open(ep: TcpEndpoint, options?: OpenOptions): Promise<MiniAppTcpDriver>;
  function open(ep: UdpEndpoint, options?: OpenOptions): Promise<MiniAppUdpDriver>;
  function open(ep: TcpEndpoint | UdpEndpoint, options?: OpenOptions): Promise<MiniAppTcpDriver | MiniAppUdpDriver>;
  function open(ep: Endpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
  function open(ep: CustomEndpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
  async function open(ep: Endpoint | CustomEndpoint, options?: OpenOptions) {
    if (ep.transport === "custom") return openCustomEndpoint(ep, options);
    const settings = config();
    if (ep.transport !== "net") return openBle(settings, ep, options);
    const api = host(settings);
    const hotspotOpen = ep.wifi && options?.retry ? new HotspotOpen() : undefined;
    function connect(target: TcpEndpoint | UdpEndpoint, signal?: AbortSignal, budget?: number) {
      const scope = { ...(signal && { signal }), ...(options?.interactive && { interactive: true }), ...(hotspotOpen && { hotspotOpen }) };
      if (target.protocol === "tcp") {
        return MiniAppTcpDriver.open(api, { ...target, connectTimeoutMs: Math.min(target.connectTimeoutMs ?? (target.wifi ? 30000 : 5000), budget ?? Infinity) },
          { ...scope, ...(settings.platform && { platform: settings.platform }) });
      }
      if (target.protocol === "udp") return MiniAppUdpDriver.open(api, target, scope);
      throw new UnsupportedError("Unknown net socket protocol");
    }
    if (!options?.retry) {
      requireSocketAccess(api, ep);
      return connect(ep, options?.signal);
    }
    const clock = api.getPerformance?.();
    return openWithRetry<TcpEndpoint | UdpEndpoint, MiniAppTcpDriver | MiniAppUdpDriver>(options, async () => {
      requireSocketAccess(api, ep);
      return ep;
    }, connect, retryableConnect, clock?.now.bind(clock)).finally(() => hotspotOpen?.close());
  }
  function find(options: NetDeviceOptions): ReadableStream<NetDevice>;
  function find(options?: CoreOptions): ReadableStream<CoreDevice>;
  function find(options?: DeviceOptions): ReadableStream<ALLBlueDevice>;
  function find(options?: DeviceOptions) {
    const settings = config();
    const api = host(settings);
    return options?.transport === "net" ? discoverNet(api, { ...options, transport: "net" }) : discover(api, settings, options);
  }
  return {
    classic: unsupportedAccessories("MiniApp Bluetooth"),
    net: { interfaces: () => interfaces(host(config())) },
    ble: bleState(config),
    ...discoveryState(config),
    ...miniAppAccess(config),
    open: open,
    devices: async (options?: CoreOptions) => devices(host(config()), options),
    discover: find,
  };
}
export type MiniAppNamespace = ReturnType<typeof namespace>;
export function createMiniAppALLBlue(config: MiniAppConfig = {}): MiniAppNamespace {
  return namespace(() => config);
}
let current: MiniAppConfig = {};
export function configureMiniApp(config: MiniAppConfig): void { current = config; }
export const ALLBlue = namespace(() => current);
