import { BridgeStatus, mapKitError } from './BridgeStatus';
import type { AllblueUsbBridge, UsbDeviceInfo, UsbSession, UsbTransfer } from './AllblueUsbBridge';

const HID_CLASS = 0x03;
const GET_REPORT = 0x01;
const SET_REPORT = 0x09;
const INPUT_REPORT = 0x0100;
const OUTPUT_REPORT = 0x0200;

// All rights and interface ownership are shared with USB. Only HID can use
// class control reports when interrupt I/O is unavailable.
export class AllblueHidBridge {
  private readonly usb: AllblueUsbBridge;

  constructor(usb: AllblueUsbBridge) {
    this.usb = usb;
  }

  list(): UsbDeviceInfo[] {
    return this.usb.list().filter((device: UsbDeviceInfo) =>
      device.interfaces.some((iface) => iface.class === HID_CLASS));
  }

  async interrupt(session: UsbSession, address: number, data: Uint8Array, limit: number,
    timeoutMs: number): Promise<UsbTransfer> {
    try {
      return await session.interrupt(address, data, limit, timeoutMs);
    } catch (error) {
      const failure = mapKitError(error as Error);
      const iface = session.hidInterface(address);
      if (failure.status !== BridgeStatus.Unsupported || iface === undefined) throw failure;
      // The core can select a numbered report explicitly through USB_CONTROL.
      // For raw interrupt emulation, only report zero can be requested for IN.
      if ((address & 0x80) !== 0) {
        return session.control(0xa1, GET_REPORT, INPUT_REPORT, iface, new Uint8Array(0), limit, timeoutMs);
      }
      const reportId = data.length > 0 ? data[0] : 0;
      return session.control(0x21, SET_REPORT, OUTPUT_REPORT | reportId, iface, data, 0, timeoutMs);
    }
  }
}
