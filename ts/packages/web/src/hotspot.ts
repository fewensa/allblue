import { UnsupportedError, type ReadOptions, type WifiAccessPoint, type WifiHotspotConfig,
  type WifiHotspotInfo, type WifiHotspotSession } from "@allbluex/core";

function unsupported(): never {
  throw new UnsupportedError("The browser does not expose Wi-Fi hotspot associations");
}

export const WifiHotspot = {
  cancelConnect() {},
  async scan(_options?: ReadOptions): Promise<WifiAccessPoint[]> { return unsupported(); },
  async currentNetwork(): Promise<WifiHotspotInfo | null> { return unsupported(); },
  async connect(_config: WifiHotspotConfig): Promise<WifiHotspotSession> { return unsupported(); },
};
