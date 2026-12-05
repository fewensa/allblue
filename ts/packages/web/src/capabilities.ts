import { supportsTransport as containsTransport, type ConcreteTransport, type Transport } from "@allbluex/core";
import { getWebNavigator, supportsConnectionEvents } from "./web_types.js";

export function supportedTransports(): ReadonlySet<ConcreteTransport> {
  const { bluetooth, usb, serial } = getWebNavigator();
  const available = new Set<ConcreteTransport>();
  if (bluetooth?.requestDevice || bluetooth?.getDevices) available.add("ble");
  if (usb?.requestDevice || usb?.getDevices || supportsConnectionEvents(usb)) available.add("usb");
  if (serial?.requestPort || serial?.getPorts || supportsConnectionEvents(serial)) available.add("serial");
  return available;
}

export function supportsTransport(transport: Transport): boolean {
  return containsTransport(transport, supportedTransports());
}

export function unsupportedTransport(transport: Transport): string {
  return transport === "all" ? "No ALLBlue transports are supported in this browser"
    : `Transport '${transport}' is not supported in this browser`;
}
