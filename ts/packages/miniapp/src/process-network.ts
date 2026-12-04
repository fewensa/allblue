import { UnsupportedError, type ProcessNetworkLease, type ProcessNetworkTarget } from "@allbluex/core";

export class ProcessNetworkBinding {
  static async acquire(_target: ProcessNetworkTarget): Promise<ProcessNetworkLease> {
    throw new UnsupportedError("MiniApp socket Wi-Fi binding cannot change the host process default");
  }
}
