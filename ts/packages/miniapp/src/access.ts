import {
  CancelledError, InvalidArgumentError, PermissionError, TimeoutError, UnsupportedError,
  type AccessRequest, type AccessResult, type Endpoint, type SignalOptions,
} from "@allbluex/core";
import { requireDiscovery } from "./discovery-state.js";
import { AdapterUnavailableError, call, host, type MiniAppApi, type MiniAppConfig } from "./host.js";
import { bounded, check } from "./wait.js";

type Intent = "status" | "request";
type TargetRequest = Extract<AccessRequest, { endpoint: Endpoint }>;

function failure(error: unknown): AccessResult<never> {
  const message = error instanceof Error ? error.message : String(error);
  if (error instanceof TimeoutError) return { status: "timeout", message };
  if (error instanceof CancelledError) return { status: "cancelled", message };
  if (error instanceof UnsupportedError) return { status: "unsupported", message };
  if (error instanceof PermissionError) return { status: "denied", message };
  throw error;
}

export function requireSocketAccess(api: MiniAppApi, endpoint: Extract<Endpoint, { transport: "net" }>) {
  if (!(endpoint.protocol === "tcp" ? api.createTCPSocket : api.createUDPSocket)) {
    throw new UnsupportedError("Missing MiniApp socket API for " + endpoint.protocol);
  }
}

const pendingGrants = new WeakMap<MiniAppApi, Map<string, Promise<unknown>>>();

function authorize(api: MiniAppApi, request: Exclude<AccessRequest, { operation: "localNetwork" }>, signal?: AbortSignal) {
  const grant = () => call(api, "authorize", { scope: "scope.bluetooth" });
  // An abortable caller owns its callback lifetime separately.
  if (signal) return bounded(grant, signal);
  const target = request.operation === "discover" ? request.transport :
    request.endpoint.transport === "ble" ? request.endpoint.deviceId : "";
  const key = JSON.stringify([request.operation, target]);
  let pending = pendingGrants.get(api);
  if (!pending) { pending = new Map(); pendingGrants.set(api, pending); }
  const existing = pending.get(key);
  if (existing) return existing;
  const grants = pending;
  const started = grant().finally(() => grants.delete(key));
  grants.set(key, started);
  return started;
}

import { availableTransports, supportsBleDiscovery, unsupportedTransport } from "./capabilities.js";

async function prepare(api: MiniAppApi, request: AccessRequest, intent: Intent, signal?: AbortSignal): Promise<AccessResult> {
  check(signal);
  if (request.operation === "localNetwork") return { status: "unsupported" };
  const endpoint = request.operation === "discover" ? undefined : request.endpoint;
  const transport = request.operation === "discover" ? request.transport : request.endpoint.transport;
  const available = availableTransports(api);
  if (transport === "all" ? !available.size : !available.has(transport)) {
    return { status: "unsupported", message: unsupportedTransport(transport) };
  }
  if (transport === "all" && !supportsBleDiscovery(api)) return { status: "ready", endpoint: undefined };
  if (request.operation === "pair" || request.operation === "select") {
    return { status: "unsupported", message: "Select a discovered BLE device in the application; MiniApp has no device chooser or Classic pairing API" };
  }
  if (request.operation === "discover") requireDiscovery(api, transport === "all" ? "ble" : transport);
  if (transport === "net") {
    if (endpoint?.transport === "net") requireSocketAccess(api, endpoint);
    return { status: "ready", endpoint };
  }
  if (transport !== "ble" && transport !== "all") return { status: "unsupported" };
  if (!api.openBluetoothAdapter || (request.operation === "open" && !api.createBLEConnection)) {
    return { status: "unsupported", message: "Missing MiniApp Bluetooth operation" };
  }
  if (endpoint?.transport === "ble" && !endpoint.deviceId) {
    return { status: "selectionNeeded", message: "Choose an exact deviceId from BLE discovery" };
  }
  const authorization = api.getAppAuthorizeSetting?.().bluetoothAuthorized;
  if (authorization === "denied") return { status: "denied", message: "Bluetooth is denied in OS settings" };
  if (api.getSystemSetting?.().bluetoothEnabled === false) return { status: "poweredOff" };
  if (authorization === "not determined") return { status: "requiresOperation" };

  if (api.getSetting) {
    const settings = await bounded(() => call(api, "getSetting", {}), signal);
    const grant = settings.authSetting?.["scope.bluetooth"];
    if (grant === true) return { status: "ready", endpoint };
    if (grant === false) return { status: "denied", message: "Enable Bluetooth in the MiniApp settings" };
    if (intent === "status") return { status: "permissionNeeded" };
  } else if (api.getBluetoothAdapterState) {
    // Successful reads of an initialized and available adapter are observable.
    // Unknown OS radio state or the presence of a host method alone is insufficient.
    try {
      const current = await bounded(() => call(api, "getBluetoothAdapterState", {}), signal);
      if (current.available === true) return { status: "ready", endpoint };
    } catch (error) {
      if (!(error instanceof Error) || (error instanceof PermissionError && !(error instanceof AdapterUnavailableError)) ||
          error instanceof CancelledError || error instanceof TimeoutError) throw error;
    }
  }

  if (intent === "status") return { status: "unknown" };
  if (!api.authorize || !api.getSetting) return { status: "requiresOperation" };
  await authorize(api, request, signal);
  check(signal);
  return { status: "ready", endpoint };
}

export function miniAppAccess(config: () => MiniAppConfig) {
  function run(request: TargetRequest, intent: Intent, options?: SignalOptions): Promise<AccessResult<Endpoint>>;
  function run(request: AccessRequest, intent: Intent, options?: SignalOptions): Promise<AccessResult>;
  async function run(request: AccessRequest, intent: Intent, options: SignalOptions = {}) {
    try {
      if (request.operation === "localNetwork") {
        check(options.signal);
        return { status: "unsupported" } as const;
      }
      return await prepare(host(config()), request, intent, options.signal);
    }
    catch (error) { return failure(error); }
  }
  function requestAccess(request: TargetRequest, options?: SignalOptions): Promise<AccessResult<Endpoint>>;
  function requestAccess(request: AccessRequest, options?: SignalOptions): Promise<AccessResult>;
  function requestAccess(request: AccessRequest, options?: SignalOptions) { return run(request, "request", options); }
  return {
    requestAccess,
    accessStatus: (request: AccessRequest, options?: SignalOptions) => run(request, "status", options),
  };
}

export async function requireMiniAppAccess(api: MiniAppApi, request: AccessRequest, interactive = false, signal?: AbortSignal) {
  const outcome = await prepare(api, request, interactive ? "request" : "status", signal);
  check(signal);
  if (outcome.status === "ready" || (interactive && outcome.status === "requiresOperation")) return;
  const message = outcome.message ?? "MiniApp access: " + outcome.status;
  if (outcome.status === "unsupported") throw new UnsupportedError(message);
  if (outcome.status === "selectionNeeded") throw new InvalidArgumentError(message);
  throw new PermissionError(message);
}
