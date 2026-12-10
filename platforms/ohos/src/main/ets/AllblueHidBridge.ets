import type { AllblueUsbBridge, UsbDeviceInfo, UsbSession, UsbTransfer } from './AllblueUsbBridge';

const HID_CLASS = 0x03;
const GET_REPORT = 0x01;
const SET_REPORT = 0x09;

// Rust owns the HID report descriptor and selects the report type and ID.
// Preserve the USB request and data when it falls back to control transfers.
export class AllblueHidBridge {
  private readonly usb: AllblueUsbBridge;

  constructor(usb: AllblueUsbBridge) {
    this.usb = usb;
  }

  list(): UsbDeviceInfo[] {
    return this.usb.list().filter((device: UsbDeviceInfo) =>
      device.interfaces.some((iface) => iface.class === HID_CLASS));
  }

  interrupt(session: UsbSession, address: number, data: Uint8Array, limit: number,
    timeoutMs: number): Promise<UsbTransfer> {
    // Unsupported is the signal for Rust to select GET_REPORT or SET_REPORT.
    return session.interrupt(address, data, limit, timeoutMs);
  }

  controlReport(session: UsbSession, type: number, request: number, value: number, index: number,
    data: Uint8Array, limit: number, timeoutMs: number): Promise<UsbTransfer> | undefined {
    const report = (type === 0xa1 && request === GET_REPORT) || (type === 0x21 && request === SET_REPORT);
    if (!report || !session.isHidInterface(index)) return undefined;
    return session.control(type, request, value, index, data, limit, timeoutMs);
  }
}
