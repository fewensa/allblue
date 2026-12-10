import type { BusinessError } from '@kit.BasicServicesKit';
import { usbManager } from '@kit.BasicServicesKit';
import { BridgeError, BridgeStatus, closeQuietly, mapKitError, transferLength } from './BridgeStatus';
import { sanitizeDeviceText } from './DeviceText';
import { SerialQueue } from './SerialQueue';

export interface UsbEndpointInfo {
  address: number;
  kind: number;
  max_packet_size: number;
}

export interface UsbInterfaceInfo {
  number: number;
  alternate: number;
  class: number;
  subclass: number;
  protocol: number;
  configuration: number;
  endpoints: UsbEndpointInfo[];
}

export interface UsbDeviceInfo {
  id: string;
  vid: number;
  pid: number;
  name?: string;
  manufacturer?: string;
  serial_number?: string;
  interfaces: UsbInterfaceInfo[];
}

export interface UsbTransfer {
  length: number;
  data?: Uint8Array;
}

const IN = 0x80;
const MAX_TRANSFER = 199 * 1024;

export class AllblueUsbBridge {
  supported(): boolean {
    return typeof usbManager?.getDevices === 'function';
  }

  supportsInterrupt(): boolean {
    return typeof usbManager?.usbSubmitTransfer === 'function' && typeof usbManager?.usbCancelTransfer === 'function';
  }

  list(): UsbDeviceInfo[] {
    try {
      return usbManager.getDevices().map((dev: usbManager.USBDevice): UsbDeviceInfo => {
        const interfaces: UsbInterfaceInfo[] = [];
        for (const config of dev.configs) {
          for (const iface of config.interfaces) {
            const endpoints = iface.endpoints.map((ep: usbManager.USBEndpoint): UsbEndpointInfo => {
              return { address: ep.address, kind: ep.attributes & 3, max_packet_size: ep.maxPacketSize };
            });
            interfaces.push({
              number: iface.id, alternate: iface.alternateSetting, class: iface.clazz, subclass: iface.subClass,
              protocol: iface.protocol, configuration: config.id, endpoints: endpoints
            });
          }
        }
        return {
          id: dev.name, vid: dev.vendorId, pid: dev.productId, name: sanitizeDeviceText(dev.productName),
          manufacturer: sanitizeDeviceText(dev.manufacturerName), serial_number: sanitizeDeviceText(dev.serial),
          interfaces: interfaces
        };
      });
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  async right(id: string, interactive: boolean): Promise<void> {
    this.device(id);
    try {
      if (usbManager.hasRight(id)) return;
      if (interactive && await usbManager.requestRight(id)) return;
      throw new BridgeError(BridgeStatus.Permission, 'USB device authorization is required');
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  connect(id: string): UsbSession {
    const device = this.device(id);
    try {
      if (!usbManager.hasRight(id)) throw new BridgeError(BridgeStatus.Permission, 'USB device authorization is required');
      return new UsbSession(device, usbManager.connectDevice(device), this.supportsInterrupt());
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  private device(id: string): usbManager.USBDevice {
    try {
      const device = usbManager.getDevices().find((item: usbManager.USBDevice) => item.name === id);
      if (device === undefined) throw new BridgeError(BridgeStatus.NotFound, 'USB device is not attached');
      return device;
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }
}

export class UsbSession {
  private readonly device: usbManager.USBDevice;
  private readonly pipe: usbManager.USBDevicePipe;
  private readonly claimed: Map<number, usbManager.USBInterface> = new Map<number, usbManager.USBInterface>();
  private readonly input: SerialQueue = new SerialQueue();
  private readonly output: SerialQueue = new SerialQueue();
  private readonly controls: SerialQueue = new SerialQueue();
  private readonly interrupts: Set<usbManager.UsbDataTransferParams> = new Set<usbManager.UsbDataTransferParams>();
  private configuration?: usbManager.USBConfiguration;
  private interruptAvailable: boolean;
  private closed: boolean = false;
  private activeTransfers: number = 0;

  constructor(device: usbManager.USBDevice, pipe: usbManager.USBDevicePipe, supportsInterrupt: boolean) {
    this.device = device;
    this.pipe = pipe;
    this.configuration = device.configs[0];
    this.interruptAvailable = supportsInterrupt;
  }

  setConfiguration(value: number): void {
    this.ensureOpen();
    if (this.configuration?.id === value) return;
    if (this.claimed.size !== 0 || this.activeTransfers !== 0) {
      throw new BridgeError(BridgeStatus.Busy, 'Release USB interfaces before changing configuration');
    }
    const config = this.device.configs.find((candidate: usbManager.USBConfiguration) => candidate.id === value);
    if (config === undefined) throw new BridgeError(BridgeStatus.NotFound, 'USB configuration is absent');
    this.checkResult(usbManager.setConfiguration(this.pipe, config), BridgeStatus.Io, 'USB set configuration failed');
    this.configuration = config;
  }

  claim(id: number, alternate: number): void {
    this.ensureOpen();
    const held = this.claimed.get(id);
    if (held?.alternateSetting === alternate) return;
    if (this.activeTransfers !== 0) throw new BridgeError(BridgeStatus.Busy, 'USB transfers are active');
    const iface = this.configuration?.interfaces.find((item: usbManager.USBInterface) =>
      item.id === id && item.alternateSetting === alternate);
    if (iface === undefined) throw new BridgeError(BridgeStatus.NotFound, 'USB interface is absent');
    if (held === undefined) {
      // Keep any kernel driver in control and surface Busy if the interface is occupied.
      this.checkResult(usbManager.claimInterface(this.pipe, iface, false), BridgeStatus.Busy, 'USB interface claim failed');
    }
    try {
      if (alternate !== 0 || held !== undefined) {
        this.checkResult(usbManager.setInterface(this.pipe, iface), BridgeStatus.Busy, 'USB alternate setting failed');
      }
    } catch (error) {
      if (held === undefined) closeQuietly(() => { usbManager.releaseInterface(this.pipe, iface); });
      throw error;
    }
    this.claimed.set(id, iface);
  }

  release(id: number): void {
    if (this.activeTransfers !== 0) throw new BridgeError(BridgeStatus.Busy, 'USB transfers are active');
    const iface = this.claimed.get(id);
    if (iface === undefined) return;
    this.checkResult(usbManager.releaseInterface(this.pipe, iface), BridgeStatus.Io, 'USB interface release failed');
    this.claimed.delete(id);
  }

  async control(type: number, request: number, value: number, index: number, data: Uint8Array,
    limit: number, timeoutMs: number): Promise<UsbTransfer> {
    const input = (type & IN) !== 0;
    const buffer = this.transferBuffer(input, data, limit, 0xffff);
    const params: usbManager.USBDeviceRequestParams = {
      bmRequestType: type, bRequest: request, wValue: value, wIndex: index, wLength: buffer.length, data: buffer
    };
    const length = await this.controls.submit(() => this.runTransfer(
      () => usbManager.usbControlTransfer(this.pipe, params, this.timeout(timeoutMs)), buffer.length));
    return { length: length, data: input ? buffer.slice(0, length) : undefined };
  }

  async bulk(address: number, data: Uint8Array, limit: number, timeoutMs: number): Promise<UsbTransfer> {
    const input = (address & IN) !== 0;
    const buffer = this.transferBuffer(input, data, limit, MAX_TRANSFER);
    const queue = input ? this.input : this.output;
    const length = await queue.submit(() => this.runTransfer(() => {
      const endpoint = this.endpoint(address, 2);
      return usbManager.bulkTransfer(this.pipe, endpoint, buffer, this.timeout(timeoutMs));
    }, buffer.length));
    return { length: length, data: input ? buffer.slice(0, length) : undefined };
  }

  async interrupt(address: number, data: Uint8Array, limit: number, timeoutMs: number): Promise<UsbTransfer> {
    if (!this.interruptAvailable) {
      throw new BridgeError(BridgeStatus.Unsupported, 'USB interrupt transfers are unavailable');
    }
    const input = (address & IN) !== 0;
    const buffer = this.transferBuffer(input, data, limit, MAX_TRANSFER);
    const queue = input ? this.input : this.output;
    const length = await queue.submit(() => this.runTransfer(() => {
      this.endpoint(address, 3);
      return this.submitInterrupt(address, buffer, timeoutMs);
    }, buffer.length));
    return { length: length, data: input ? buffer.slice(0, length) : undefined };
  }

  hidInterface(address: number): number | undefined {
    for (const iface of this.claimed.values()) {
      if (iface.clazz === 3 && iface.endpoints.some((ep: usbManager.USBEndpoint) => ep.address === address)) {
        return iface.id;
      }
    }
    return undefined;
  }

  cancel(): void {
    this.input.cancel();
    this.output.cancel();
    this.controls.cancel();
    this.interrupts.forEach((request: usbManager.UsbDataTransferParams) => {
      closeQuietly(() => usbManager.usbCancelTransfer(request));
    });
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    const error = new BridgeError(BridgeStatus.Disconnected, 'USB pipe closed');
    this.input.close(error);
    this.output.close(error);
    this.controls.close(error);
    this.interrupts.forEach((request: usbManager.UsbDataTransferParams) => {
      closeQuietly(() => usbManager.usbCancelTransfer(request));
    });
    this.claimed.forEach((iface: usbManager.USBInterface) => {
      closeQuietly(() => { usbManager.releaseInterface(this.pipe, iface); });
    });
    this.claimed.clear();
    closeQuietly(() => { usbManager.closePipe(this.pipe); });
  }

  private submitInterrupt(address: number, buffer: Uint8Array, timeoutMs: number): Promise<number> {
    return new Promise<number>((resolve, reject) => {
      const params: usbManager.UsbDataTransferParams = {
        devPipe: this.pipe, flags: usbManager.UsbTransferFlags.USB_TRANSFER_SHORT_NOT_OK,
        endpoint: address, type: usbManager.UsbEndpointTransferType.TRANSFER_TYPE_INTERRUPT,
        timeout: this.timeout(timeoutMs), length: buffer.length,
        callback: (error: BusinessError, result: usbManager.SubmitTransferCallback) => {
          this.interrupts.delete(params);
          if (error?.code) {
            reject(mapKitError(error));
            return;
          }
          switch (result.status) {
            case usbManager.UsbTransferStatus.TRANSFER_COMPLETED:
              resolve(result.actualLength);
              break;
            case usbManager.UsbTransferStatus.TRANSFER_TIMED_OUT:
              reject(new BridgeError(BridgeStatus.Timeout, 'USB interrupt timed out'));
              break;
            case usbManager.UsbTransferStatus.TRANSFER_CANCELED:
              reject(new BridgeError(BridgeStatus.Cancelled, 'USB interrupt cancelled'));
              break;
            case usbManager.UsbTransferStatus.TRANSFER_NO_DEVICE:
              reject(new BridgeError(BridgeStatus.Disconnected, 'USB device removed'));
              break;
            case usbManager.UsbTransferStatus.TRANSFER_OVERFLOW:
              reject(new BridgeError(BridgeStatus.PacketTooBig, 'USB interrupt overflow'));
              break;
            default:
              reject(new BridgeError(BridgeStatus.Io, 'USB interrupt transfer failed'));
          }
        },
        userData: new Uint8Array(0), buffer: buffer, isoPacketCount: 0
      };
      this.interrupts.add(params);
      try {
        usbManager.usbSubmitTransfer(params);
      } catch (error) {
        this.interrupts.delete(params);
        const failure = mapKitError(error as Error);
        if (failure.status === BridgeStatus.Unsupported) this.interruptAvailable = false;
        reject(failure);
      }
    });
  }

  private timeout(timeoutMs: number): number {
    // OHOS USB treats zero as infinite. Use its smallest finite timeout for a poll.
    return Math.max(1, Math.min(timeoutMs, 0x7fffffff));
  }

  private endpoint(address: number, kind: number): usbManager.USBEndpoint {
    for (const iface of this.claimed.values()) {
      const ep = iface.endpoints.find((item: usbManager.USBEndpoint) =>
        item.address === address && (item.attributes & 3) === kind);
      if (ep !== undefined) return ep;
    }
    throw new BridgeError(BridgeStatus.NotFound, 'USB endpoint is not on a claimed interface');
  }

  private transferBuffer(input: boolean, data: Uint8Array, limit: number, max: number): Uint8Array {
    if ((input ? limit : data.length) > max) {
      throw new BridgeError(BridgeStatus.PacketTooBig, 'USB transfer exceeds the HarmonyOS limit');
    }
    return input ? new Uint8Array(limit) : data.slice();
  }

  private async runTransfer(task: () => Promise<number>, capacity: number): Promise<number> {
    this.ensureOpen();
    this.activeTransfers++;
    try {
      const result = await task();
      if (result < 0 && !this.attached()) throw new BridgeError(BridgeStatus.Disconnected, 'USB device removed');
      return transferLength(result, capacity);
    } catch (error) {
      const failure = mapKitError(error as Error);
      if (failure.status === BridgeStatus.Disconnected) this.close();
      throw failure;
    } finally {
      this.activeTransfers--;
    }
  }

  private checkResult(result: number, status: BridgeStatus, message: string): void {
    if (result === 0) return;
    if (!this.attached()) status = BridgeStatus.Disconnected;
    else if (result === 88080488 || result === 14400001 || !usbManager.hasRight(this.device.name)) status = BridgeStatus.Permission;
    else if (result === 88080486 || result === 14400007) status = BridgeStatus.Busy;
    throw new BridgeError(status, message, result);
  }

  private attached(): boolean {
    return usbManager.getDevices().some((device: usbManager.USBDevice) => device.name === this.device.name &&
      device.busNum === this.device.busNum && device.devAddress === this.device.devAddress);
  }

  private ensureOpen(): void {
    if (this.closed) throw new BridgeError(BridgeStatus.Disconnected, 'USB pipe closed');
  }
}
