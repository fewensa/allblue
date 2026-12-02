import { bleProfiles, transports, writeModes, type CustomFlowConfig, type Endpoint } from "@allbluex/core";
export function nativeFlow(flow: CustomFlowConfig) {
  return { initialMtu: flow.initialMtu, initialCredits: flow.initialCredits, parsePacket: flow.parsePacket.bind(flow) };
}
export function nativeEndpoint(e: Endpoint) {
  const transport = transports[e.transport];
  switch (e.transport) {
    case "ble": return { ...e, transport, writeWithResponse: e.writeWithResponse === undefined ? -1 : +e.writeWithResponse,
      writeMode: writeModes[e.writeMode ?? "default"], profile: bleProfiles[e.profile ?? "auto"],
      customFlow: e.customFlow && nativeFlow(e.customFlow) };
    case "classic": return { ...e, transport, secure: +(e.secure ?? true) };
    case "usb": return { ...e, transport, backend: ["auto", "usbprint", "winusb", "libusb"].indexOf(e.backend ?? "auto") };
    case "serial": return { ...e, transport, parity: ["none", "odd", "even"].indexOf(e.parity ?? "none"),
      flowControl: ["none", "rts-cts", "xon-xoff"].indexOf(e.flowControl ?? "none") };
  }
}
