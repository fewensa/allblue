import type { Page } from "@playwright/test";

export async function installW3cWireSimulators(page: Page): Promise<void> {
  await page.addInitScript(() => {
    function toUint8(data: BufferSource): Uint8Array {
      if (data instanceof ArrayBuffer) {
        return new Uint8Array(data.slice(0));
      }
      return new Uint8Array(data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength));
    }

    // 1. Spec-compliant WebUSB wire simulator: 0x07 Printer + 0xFF Vendor twins.
    function createUsbTwin(config: {
      vendorId: number;
      productId: number;
      productName: string;
      serialNumber: string;
      interfaceClass: number;
      interfaceNumber: number;
      outEndpoint: number;
      inEndpoint: number;
    }) {
      const rxQueue: Uint8Array[] = [];
      const rxWaiters: Array<(chunk: Uint8Array | null) => void> = [];
      const txLog: Uint8Array[] = [];
      let opened = false;
      let claimed = false;

      const pushInbound = (bytes: Uint8Array) => {
        const waiter = rxWaiters.shift();
        if (waiter) waiter(bytes);
        else rxQueue.push(bytes);
      };

      const alternate = {
        alternateSetting: 0,
        interfaceClass: config.interfaceClass,
        interfaceSubclass: config.interfaceClass === 0x07 ? 0x01 : 0x00,
        interfaceProtocol: config.interfaceClass === 0x07 ? 0x02 : 0x00,
        endpoints: [
          {
            endpointNumber: config.outEndpoint,
            direction: "out",
            type: "bulk",
            packetSize: 64,
          },
          {
            endpointNumber: config.inEndpoint,
            direction: "in",
            type: "bulk",
            packetSize: 64,
          },
        ],
      };

      const configuration = {
        configurationValue: 1,
        interfaces: [
          {
            interfaceNumber: config.interfaceNumber,
            alternate,
            alternates: [alternate],
          },
        ],
      };

      return {
        vendorId: config.vendorId,
        productId: config.productId,
        productName: config.productName,
        serialNumber: config.serialNumber,
        get opened() {
          return opened;
        },
        configuration,
        configurations: [configuration],
        __txLog: txLog,
        async open() {
          opened = true;
        },
        async close() {
          opened = false;
          claimed = false;
          while (rxWaiters.length > 0) {
            rxWaiters.shift()?.(null);
          }
        },
        async selectConfiguration(_v: number) {},
        async claimInterface(num: number) {
          if (num !== config.interfaceNumber) {
            throw new DOMException("Interface not found", "NotFoundError");
          }
          claimed = true;
        },
        async releaseInterface(_num: number) {
          claimed = false;
        },
        async transferOut(ep: number, data: BufferSource) {
          if (!opened || !claimed || ep !== config.outEndpoint) {
            throw new DOMException("USB device not ready", "NetworkError");
          }
          const copy = toUint8(data);
          txLog.push(copy);
          // Loopback echo over Bulk IN.
          queueMicrotask(() => pushInbound(copy));
          return { bytesWritten: copy.byteLength, status: "ok" };
        },
        async transferIn(ep: number, length: number) {
          if (!opened || !claimed || ep !== config.inEndpoint) {
            throw new DOMException("USB device closed", "NetworkError");
          }
          let chunk = rxQueue.shift();
          if (!chunk) {
            chunk =
              (await new Promise<Uint8Array | null>(resolve => {
                rxWaiters.push(resolve);
              })) ?? undefined;
          }
          if (!chunk || !opened) {
            throw new DOMException("USB disconnected", "NetworkError");
          }
          const slice = chunk.subarray(0, Math.min(length, chunk.byteLength));
          const buf = new Uint8Array(slice.byteLength);
          buf.set(slice);
          return {
            status: "ok",
            data: new DataView(buf.buffer),
          };
        },
      };
    }

    const usbDevices = [
      createUsbTwin({
        vendorId: 0x0fe6,
        productId: 0x811e,
        productName: "ALLBlue USB Printer 0x07 Twin",
        serialNumber: "USB-PRN-001",
        interfaceClass: 0x07,
        interfaceNumber: 0,
        outEndpoint: 1,
        inEndpoint: 2,
      }),
      createUsbTwin({
        vendorId: 0x1209,
        productId: 0xa11b,
        productName: "ALLBlue USB Vendor 0xFF Twin",
        serialNumber: "USB-VND-002",
        interfaceClass: 0xff,
        interfaceNumber: 1,
        outEndpoint: 3,
        inEndpoint: 4,
      }),
    ];

    const usbTarget = new EventTarget();
    Object.defineProperty(navigator, "usb", {
      configurable: true,
      value: {
        async getDevices() {
          return usbDevices;
        },
        async requestDevice(opts: { filters: Array<{ vendorId?: number; productId?: number }> }) {
          const found = usbDevices.find(d =>
            opts.filters.some(
              f =>
                (f.vendorId === undefined || f.vendorId === d.vendorId) &&
                (f.productId === undefined || f.productId === d.productId),
            ),
          );
          if (!found) throw new DOMException("No matching USB device", "NotFoundError");
          return found;
        },
        addEventListener: usbTarget.addEventListener.bind(usbTarget),
        removeEventListener: usbTarget.removeEventListener.bind(usbTarget),
      },
    });

    // 2. Spec-compliant Web Serial wire simulator preserving full 0x00..=0xFF transparency.
    function createSerialTwin(vid: number, pid: number) {
      let opened = false;
      let readableController: ReadableStreamDefaultController<Uint8Array> | null = null;
      let readable: ReadableStream<Uint8Array> | null = null;
      let writable: WritableStream<Uint8Array> | null = null;

      return {
        getInfo() {
          return { usbVendorId: vid, usbProductId: pid };
        },
        get readable() {
          return readable;
        },
        get writable() {
          return writable;
        },
        async open(_opts: { baudRate: number }) {
          opened = true;
          readable = new ReadableStream<Uint8Array>({
            start(controller) {
              readableController = controller;
            },
            cancel() {
              readableController = null;
            },
          });
          writable = new WritableStream<Uint8Array>({
            write(chunk) {
              if (!opened) throw new DOMException("Port closed", "NetworkError");
              const copy = new Uint8Array(chunk.byteLength);
              copy.set(chunk);
              // Echo every byte 0x00..=0xFF verbatim without CR/LF or XON/XOFF mangling.
              readableController?.enqueue(copy);
            },
          });
        },
        async close() {
          opened = false;
          try {
            readableController?.close();
          } catch {
            // Already closed.
          }
          readableController = null;
          readable = null;
          writable = null;
        },
      };
    }

    const serialPorts = [createSerialTwin(0x0403, 0x6001)];
    const serialTarget = new EventTarget();
    Object.defineProperty(navigator, "serial", {
      configurable: true,
      value: {
        async getPorts() {
          return serialPorts;
        },
        async requestPort() {
          return serialPorts[0];
        },
        addEventListener: serialTarget.addEventListener.bind(serialTarget),
        removeEventListener: serialTarget.removeEventListener.bind(serialTarget),
      },
    });

    // 3. Spec-compliant WebHID wire simulator: Report ID 0x00 unnumbered & 0x01/0x02/0x05 numbered.
    function createHidTwin(config: {
      vendorId: number;
      productId: number;
      productName: string;
      numbered: boolean;
    }) {
      const target = new EventTarget();
      const features = new Map<number, Uint8Array>();
      let opened = false;

      const device = {
        vendorId: config.vendorId,
        productId: config.productId,
        productName: config.productName,
        get opened() {
          return opened;
        },
        collections: [
          {
            usagePage: 0xff00,
            usage: 0x0001,
            inputReports: [
              {
                reportId: config.numbered ? 0x01 : 0x00,
                items: [{ reportSize: 8, reportCount: config.numbered ? 16 : 64 }],
              },
            ],
            outputReports: [
              {
                reportId: config.numbered ? 0x02 : 0x00,
                items: [{ reportSize: 8, reportCount: config.numbered ? 32 : 64 }],
              },
            ],
            featureReports: [
              {
                reportId: config.numbered ? 0x05 : 0x00,
                items: [{ reportSize: 8, reportCount: config.numbered ? 64 : 32 }],
              },
            ],
          },
        ],
        async open() {
          opened = true;
        },
        async close() {
          opened = false;
        },
        async sendReport(reportId: number, data: BufferSource) {
          if (!opened) throw new DOMException("HID closed", "InvalidStateError");
          const payload = toUint8(data);
          // Echo output report back as inputreport (numbered Output 0x02 maps to Input 0x01 or preserves ID).
          const echoReportId = config.numbered && reportId === 0x02 ? 0x01 : reportId;
          queueMicrotask(() => {
            const event = new Event("inputreport") as Event & {
              device: unknown;
              reportId: number;
              data: DataView;
            };
            Object.defineProperties(event, {
              device: { value: device },
              reportId: { value: echoReportId },
              data: { value: new DataView(payload.buffer, payload.byteOffset, payload.byteLength) },
            });
            target.dispatchEvent(event);
          });
        },
        async sendFeatureReport(reportId: number, data: BufferSource) {
          if (!opened) throw new DOMException("HID closed", "InvalidStateError");
          features.set(reportId, toUint8(data));
        },
        async receiveFeatureReport(reportId: number) {
          if (!opened) throw new DOMException("HID closed", "InvalidStateError");
          const stored = features.get(reportId) ?? new Uint8Array(0);
          // W3C WebHID prepends reportId byte for numbered reports (1..255), raw for 0x00.
          if (reportId === 0) {
            const copy = new Uint8Array(stored.byteLength);
            copy.set(stored);
            return new DataView(copy.buffer);
          }
          const prefixed = new Uint8Array(stored.byteLength + 1);
          prefixed[0] = reportId;
          prefixed.set(stored, 1);
          return new DataView(prefixed.buffer);
        },
        addEventListener: target.addEventListener.bind(target),
        removeEventListener: target.removeEventListener.bind(target),
      };
      return device;
    }

    const hidDevices = [
      createHidTwin({
        vendorId: 0x1209,
        productId: 0x1400,
        productName: "ALLBlue HID Unnumbered 0x00 Twin",
        numbered: false,
      }),
      createHidTwin({
        vendorId: 0x1209,
        productId: 0x1401,
        productName: "ALLBlue HID Numbered 0x01/0x02/0x05 Twin",
        numbered: true,
      }),
    ];

    const hidTarget = new EventTarget();
    Object.defineProperty(navigator, "hid", {
      configurable: true,
      value: {
        async getDevices() {
          return hidDevices;
        },
        async requestDevice() {
          return hidDevices;
        },
        addEventListener: hidTarget.addEventListener.bind(hidTarget),
        removeEventListener: hidTarget.removeEventListener.bind(hidTarget),
      },
    });
  });
}
