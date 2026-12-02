import { bleProfiles, transports, writeModes, type CustomFlowConfig, type Endpoint } from "@allbluex/core";
export function nativeFlow(flow: CustomFlowConfig) {
  return { initialMtu: flow.initialMtu, initialCredits: flow.initialCredits, parsePacket: flow.parsePacket.bind(flow) };
}
export function nativeEndpoint(e: Endpoint) {
  const transport = transports[e.transport];
  switch (e.transport) {
    case "net": return e.protocol === "tcp" ? { ...e, transport, udp: 0,
      ...e.keepalive, enableNagle: +(e.nodelay === false), disableKeepalive: +(e.keepalive === null) }
      : { ...e, transport, udp: 1, broadcast: +(e.broadcast ?? false) };
    case "ble": return { ...e, transport, ivtFallbackOnCreditTimeout: +(e.ivtFallbackOnCreditTimeout ?? false), writeWithResponse: e.writeWithResponse === undefined ? -1 : +e.writeWithResponse,
      writeMode: writeModes[e.writeMode ?? "default"], profile: bleProfiles[e.profile ?? "auto"],
      customFlow: e.customFlow && nativeFlow(e.customFlow) };
    case "classic": return { ...e, transport, secure: +(e.secure ?? true) };
    case "usb": return { ...e, transport, detachKernelDriver: e.detachKernelDriver === undefined ? 0 : e.detachKernelDriver ? 1 : -1, backend: ["auto", "usbprint", "winusb", "libusb"].indexOf(e.backend ?? "auto") };
    case "serial": return { ...e, transport, parity: ["none", "odd", "even"].indexOf(e.parity ?? "none"),
      flowControl: ["none", "rts-cts", "xon-xoff"].indexOf(e.flowControl ?? "none") };
  }
}
