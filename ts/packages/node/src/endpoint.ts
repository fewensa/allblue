import { bleProfiles, transports, writeModes, type CustomFlowConfig, type Endpoint, type WifiHotspotConfig, wifiSecurityCodes, type UdpListenEndpoint } from "@allbluex/core";
export function nativeFlow(flow: CustomFlowConfig) {
  return { initialMtu: flow.initialMtu, initialCredits: flow.initialCredits, parsePacket: flow.parsePacket.bind(flow) };
}
const overflow = ["default", "block", "dropOldest", "dropNewest"];
export type NativeEndpoint = Endpoint | UdpListenEndpoint;
export function nativeWifi(config: WifiHotspotConfig, token?: object) {
  const ssid = typeof config.ssid === "string" ? { kind: "exact", value: config.ssid } : config.ssid;
  return { token, ssid: ssid.value, matchPrefix: +(ssid.kind === "prefix"), persistent: +(config.joinOnce === false),
    security: wifiSecurityCodes[config.security ?? "open"], passphrase: config.passphrase, timeoutMs: config.timeoutMs };
}
export function nativeEndpoint(e: NativeEndpoint) {
  const transport = transports[e.transport];
  switch (e.transport) {
    case "net": {
      const wifi = e.wifi && nativeWifi(e.wifi);
      return e.protocol === "tcp" ? { ...e, transport, wifi, udp: 0, overflowPolicy: overflow.indexOf(e.overflowPolicy ?? "default"),
      ...e.keepalive, enableNagle: +(e.nodelay === false), disableKeepalive: +(e.keepalive === null) }
      : { ...e, transport, wifi, udp: 1, broadcast: +(e.broadcast ?? false) };
    }
    case "ble": return { ...e, transport, serviceSelectionOrder: ["auto", "declarationOrder"].indexOf(e.serviceSelectionOrder ?? "auto"), ivtFallbackOnCreditTimeout: +(e.ivtFallbackOnCreditTimeout ?? false), writeWithResponse: e.writeWithResponse === undefined ? -1 : +e.writeWithResponse,
      writeMode: writeModes[e.writeMode ?? "default"], profile: bleProfiles[e.profile ?? "auto"],
      customFlow: e.customFlow && nativeFlow(e.customFlow) };
    case "classic": return { ...e, transport, ringCapacity: e.readBufferCapacity ?? e.ringCapacity, overflowPolicy: overflow.indexOf(e.overflowPolicy ?? "default"), secure: +(e.secure ?? true) };
    case "usb": return { ...e, transport, zeroLengthInPolicy: ["ignore", "emitEmptyPacket", "closeStream"].indexOf(e.zeroLengthInPolicy ?? "ignore"), detachKernelDriver: e.detachKernelDriver === undefined ? 0 : e.detachKernelDriver ? 1 : -1, backend: ["auto", "usbprint", "winusb", "libusb"].indexOf(e.backend ?? "auto") };
    case "serial": return { ...e, transport, parity: ["none", "odd", "even"].indexOf(e.parity ?? "none"),
      flowControl: ["none", "rts-cts", "xon-xoff"].indexOf(e.flowControl ?? "none") };
  }
}
