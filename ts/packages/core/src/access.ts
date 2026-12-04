import type { Transport } from "./device.js";
import type { ClassicEndpoint, Endpoint } from "./endpoints.js";
import type { SignalOptions } from "./channel.js";

export type AccessRequest =
  | { operation: "discover"; transport: Transport }
  | { operation: "open" | "select"; endpoint: Endpoint }
  | { operation: "pair"; endpoint: ClassicEndpoint };

export const AccessRequest = {
  discover: (transport: Transport) => ({ operation: "discover" as const, transport }),
  open: <E extends Endpoint>(endpoint: E) => ({ operation: "open" as const, endpoint }),
  select: <E extends Endpoint>(endpoint: E) => ({ operation: "select" as const, endpoint }),
  pair: (endpoint: ClassicEndpoint) => ({ operation: "pair" as const, endpoint }),
};

export type AccessStatus = "ready" | "permissionNeeded" | "selectionNeeded" | "pairingNeeded"
  | "poweredOff" | "denied" | "unsupported" | "requiresOperation" | "unknown"
  | "cancelled" | "timeout" | "missingConfiguration" | "unavailable";

export type AccessResult<E = Endpoint | undefined> =
  | { status: "ready"; endpoint: E }
  | { status: Exclude<AccessStatus, "ready">; message?: string };

export interface AccessOptions extends SignalOptions { interactive?: boolean }
