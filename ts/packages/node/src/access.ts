import {
  abortable, InternalError, InvalidArgumentError, throwIfAborted, transports, UnsupportedError,
  type AccessRequest, type AccessResult, type AccessStatus, type Endpoint, type SignalOptions,
} from "@allbluex/core";
import { addon, nativeCall, Op, type RawAccess } from "./binding.js";
import { nativeEndpoint } from "./endpoint.js";
import { pairingAccess } from "./pairing.js";

const operations = { discover: 1, open: 2, select: 3, pair: 4, localNetwork: 5 } as const;
const statuses: readonly AccessStatus[] = [
  "ready", "permissionNeeded", "selectionNeeded", "pairingNeeded", "poweredOff",
  "denied", "unsupported", "requiresOperation", "unknown", "cancelled", "timeout",
  "missingConfiguration", "unavailable",
];

function preparedEndpoint(endpoint: Endpoint, target: NonNullable<RawAccess["target"]>): Endpoint {
  switch (endpoint.transport) {
    case "ble":
      if (target.identity === undefined) throw new InternalError("Missing selected BLE identity");
      return { ...endpoint, deviceId: target.identity };
    case "classic": {
      if (target.identity === undefined) throw new InternalError("Missing paired Classic identity");
      const prepared = { ...endpoint, deviceId: target.identity };
      if (target.protocol === undefined) delete prepared.mfiProtocol;
      else prepared.mfiProtocol = target.protocol;
      return prepared;
    }
    case "usb": {
      const prepared = { ...endpoint };
      if (target.identity === undefined) delete prepared.deviceId;
      else prepared.deviceId = target.identity;
      return prepared;
    }
    case "serial":
      if (target.identity === undefined) throw new InternalError("Missing selected serial path");
      return { ...endpoint, path: target.identity };
    case "net":
      return endpoint;
  }
}

export function nativeAccess(load: () => Promise<void>) {
  async function access(request: AccessRequest, interactive: boolean, { signal }: SignalOptions = {}): Promise<AccessResult> {
    await abortable(signal, load);
    throwIfAborted(signal);
    const operation = operations[request.operation];
    if (!operation) throw new InvalidArgumentError("Unknown access operation");
    const api = addon();
    const managedPair = interactive && request.operation === "pair" && request.handler ? request : undefined;
    const openControl = signal && !managedPair ? api.openToken(null) : undefined;
    const stop = () => { if (openControl) api.cancelOpen(openControl); };
    signal?.addEventListener("abort", stop, { once: true });
    try {
      throwIfAborted(signal);
      const args = request.operation === "discover"
        ? { transport: transports[request.transport] }
        : request.operation === "localNetwork" ? {} : { target: nativeEndpoint(request.endpoint) };
      const job = { ...args, operation, openControl, interactive };
      const raw = managedPair
        ? await pairingAccess(api, job, managedPair, signal)
        : await nativeCall(() => api.run(Op.Access, null, job, 0));
      throwIfAborted(signal);
      const status = statuses[raw.status] ?? "unknown";
      if (status !== "ready") return { status, ...(raw.message && { message: raw.message }) };
      if (request.operation === "discover" || request.operation === "localNetwork") return { status, endpoint: undefined };
      if (!raw.target) throw new InternalError("Missing prepared access endpoint");
      return { status, endpoint: preparedEndpoint(request.endpoint, raw.target) };
    } catch (error) {
      throwIfAborted(signal);
      if (error instanceof UnsupportedError) return { status: "unsupported", message: error.message };
      throw error;
    } finally {
      signal?.removeEventListener("abort", stop);
    }
  }

  return {
    requestAccess: (request: AccessRequest, options?: SignalOptions) => access(request, true, options),
    accessStatus: (request: AccessRequest, options?: SignalOptions) => access(request, false, options),
  };
}
