import { AccessRequest, DisconnectedError, InvalidArgumentError, openWithRetry, UnsupportedError, type Endpoint, type OpenOptions } from "@allbluex/core";
import { requireMiniAppAccess } from "./access.js";
import { MiniAppBleChannel, type MiniAppBleEndpoint } from "./channel.js";
import { retryableConnect } from "./connect-errors.js";
import { scan } from "./discovery.js";
import { adapter, call, host, type MiniAppConfig } from "./host.js";
import { resolveProfile } from "./profile.js";
import { router } from "./router.js";
import { bounded, check } from "./wait.js";

export async function openBle(config: MiniAppConfig, ep: Endpoint | MiniAppBleEndpoint, options: OpenOptions = {}) {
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
  const perAttempt = ep.connectTimeoutMs ?? 15000;
  if (!Number.isSafeInteger(perAttempt) || perAttempt <= 0 || perAttempt > 0x7fffffff) {
    throw new InvalidArgumentError("Invalid BLE connect timeout");
  }
  const clock = api.getPerformance?.();
  const routes = router(api);
  return openWithRetry(options, async signal => {
    const deadline = Date.now() + perAttempt;
    await bounded(() => requireMiniAppAccess(api, AccessRequest.open(ep), options.interactive, signal), signal, deadline);
    await bounded(() => adapter(api), signal, deadline);
    await bounded(() => scan(api).beforeConnect(), signal, deadline);
    return deviceId;
  }, async (id, signal, remaining) => {
    const timeout = Math.min(perAttempt, remaining ?? Infinity);
    const deadline = Date.now() + timeout;
    const guard = <T>(op: () => Promise<T>) => bounded(op, signal, deadline);
    check(signal, deadline);
    routes.reserve(id);
    const close = () => call(api, "closeBLEConnection", { deviceId: id }).catch(error => {
      if (!(error instanceof DisconnectedError)) throw error;
    });
    let connectFinished = false;
    const connecting = call(api, "createBLEConnection", { deviceId: id, timeout }).finally(() => { connectFinished = true; });
    let channel: MiniAppBleChannel | undefined;
    try {
      await guard(() => connecting);
      const handles = await resolveProfile(api, id, ep, guard);
      const platform = config.platform ?? api.getDeviceInfo?.().platform ?? api.getSystemInfoSync?.().platform;
      channel = new MiniAppBleChannel(api, id, ep, handles, platform?.toLowerCase() === "android");
      await channel.start(ep.preferredMtu ?? config.preferredMtu ?? 247, guard);
      return channel;
    } catch (error) {
      if (channel) {
        const closing = channel.close();
        void closing.catch(() => {});
        await guard(() => closing);
      } else {
        // A create callback carries only the device ID. Hold the reservation until
        // the host settles it and any late successful connection has been closed.
        const late = !connectFinished;
        const closing = close();
        const cleanup = Promise.all([closing, late ? connecting.then(() => true, () => false) : false])
          .then(async ([, connected]) => { if (connected) await close(); routes.release(id); });
        void cleanup.catch(() => {});
        await guard(() => cleanup);
      }
      throw error;
    }
  }, retryableConnect, clock?.now.bind(clock));
}
