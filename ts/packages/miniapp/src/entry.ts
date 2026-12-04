import { miniAppAccess, requireMiniAppAccess, requireSocketAccess } from "./access.js";
import { AccessRequest, type AccessOptions, InvalidArgumentError, IoError, TimeoutError, UnsupportedError, type ALLBlueChannel,
  type ALLBlueDevice as CoreDevice, type DeviceOptions as CoreOptions, type Endpoint as CoreEndpoint } from "@allbluex/core";
import { discoveryState } from "./discovery-state.js";
import { bleState } from "./ble-state.js";
import { MiniAppBleChannel, type MiniAppBleEndpoint } from "./channel.js";
import { devices, discover, scan } from "./discovery.js";
import { adapter, call, host, type MiniAppConfig } from "./host.js";
import { resolveProfile } from "./profile.js";
import { router } from "./router.js";
import { bounded, check } from "./wait.js";
import { MiniAppTcpDriver, MiniAppUdpDriver } from "./net-sockets.js";
import { interfaces } from "./interfaces.js";
import { discoverNet } from "./net-discovery.js";
import type { ALLBlueDevice, DeviceOptions, Endpoint, NetDevice, NetDeviceOptions, TcpEndpoint, UdpEndpoint } from "./net-types.js";

async function openBle(config: MiniAppConfig, ep: CoreEndpoint | MiniAppBleEndpoint, { signal, interactive }: AccessOptions = {}) {
  if (ep.transport !== "ble") throw new UnsupportedError("Unsupported mini-program transport");
  const api = host(config);
  const deviceId = ep.deviceId;
  if (!deviceId) throw new InvalidArgumentError("A BLE deviceId is required");
  if (ep.preferredMtu !== undefined && (!Number.isInteger(ep.preferredMtu) || ep.preferredMtu < 23 || ep.preferredMtu > 517)) {
    throw new InvalidArgumentError("preferredMtu must be an ATT MTU between 23 and 517");
  }
  if (ep.writeStallTimeoutMs !== undefined && (!Number.isSafeInteger(ep.writeStallTimeoutMs) ||
      ep.writeStallTimeoutMs < 0 || ep.writeStallTimeoutMs > 2147483647)) {
    throw new InvalidArgumentError("Invalid writeStallTimeoutMs");
  }
  if (ep.interChunkDelayMs !== undefined && (!Number.isSafeInteger(ep.interChunkDelayMs) ||
      ep.interChunkDelayMs < 0 || ep.interChunkDelayMs > 2147483647)) throw new InvalidArgumentError("Invalid interChunkDelayMs");
  const deadline = Date.now() + (ep.connectTimeoutMs ?? 15000);
  const guard = <T>(op: () => Promise<T>) => bounded(op, signal, deadline);
  const routes = router(api);
  routes.reserve(deviceId);
  let attempted = false;
  let channel: MiniAppBleChannel | undefined;
  try {
    await guard(() => requireMiniAppAccess(api, AccessRequest.open(ep), interactive, signal));
    await guard(() => adapter(api));
    await guard(() => scan(api).beforeConnect());
    for (let attempt = 1; ; attempt++) {
      try {
        await guard(() => {
          attempted = true;
          return call(api, "createBLEConnection", { deviceId, timeout: deadline - Date.now() });
        });
        break;
      } catch (error) {
        check(signal, deadline);
        if (attempt === 3 || !(error instanceof IoError || error instanceof TimeoutError)) throw error;
        await guard(() => call(api, "closeBLEConnection", { deviceId }).catch(() => {}));
      }
    }
    const handles = await resolveProfile(api, deviceId, ep, guard);
    const platform = config.platform ?? api.getDeviceInfo?.().platform ?? api.getSystemInfoSync?.().platform;
    channel = new MiniAppBleChannel(api, deviceId, ep, handles, platform?.toLowerCase() === "android");
    await channel.start(ep.preferredMtu ?? config.preferredMtu ?? 247, guard);
    return channel;
  } catch (error) {
    // Cleanup runs even when the caller's deadline expires during a host operation.
    if (channel) {
      const closing = channel.close().catch(() => {});
      await guard(() => closing).catch(() => {});
    } else if (attempted) {
      const closing = call(api, "closeBLEConnection", { deviceId }).catch(() => {}).finally(() => routes.release(deviceId));
      await guard(() => closing).catch(() => {});
    } else routes.release(deviceId);
    throw error;
  }
}
function namespace(config: () => MiniAppConfig) {
  function open(ep: MiniAppBleEndpoint, options?: AccessOptions): Promise<MiniAppBleChannel>;
  function open(ep: TcpEndpoint, options?: AccessOptions): Promise<MiniAppTcpDriver>;
  function open(ep: UdpEndpoint, options?: AccessOptions): Promise<MiniAppUdpDriver>;
  function open(ep: TcpEndpoint | UdpEndpoint, options?: AccessOptions): Promise<MiniAppTcpDriver | MiniAppUdpDriver>;
  function open(ep: Endpoint, options?: AccessOptions): Promise<ALLBlueChannel>;
  async function open(ep: Endpoint, options?: AccessOptions) {
    const settings = config();
    if (ep.transport !== "net") return openBle(settings, ep, options);
    const api = host(settings);
    requireSocketAccess(api, ep);
    if (ep.protocol === "tcp") {
      return MiniAppTcpDriver.open(api, ep, { ...options, ...(settings.platform && { platform: settings.platform }) });
    }
    if (ep.protocol === "udp") return MiniAppUdpDriver.open(api, ep, options);
    throw new UnsupportedError("Unknown net socket protocol");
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
