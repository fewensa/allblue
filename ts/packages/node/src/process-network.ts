import { UnsupportedError, type ProcessNetworkLease, type ProcessNetworkTarget } from "@allbluex/core";

export class ProcessNetworkBinding {
  static async acquire(_target: ProcessNetworkTarget): Promise<ProcessNetworkLease> {
    throw new UnsupportedError("Node desktop sockets and DNS do not expose a process-default network selector");
  }
}
