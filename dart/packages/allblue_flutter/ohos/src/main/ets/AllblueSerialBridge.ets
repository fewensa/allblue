import type { serialManager } from '@kit.BasicServicesKit';
import { BridgeError, BridgeStatus, closeQuietly, mapKitError, transferLength } from './BridgeStatus';
import { sanitizeDeviceText } from './DeviceText';
import type { SerialKit } from './SerialKit';
import { SerialQueue } from './SerialQueue';

export interface SerialDeviceInfo {
  id: string;
  name?: string;
}

export class AllblueSerialBridge {
  private loading?: Promise<SerialKit | undefined>;

  private async load(): Promise<SerialKit | undefined> {
    if (!this.supported()) return undefined;
    if (this.loading === undefined) {
      this.loading = import('./SerialKit').then((module): SerialKit | undefined => {
        const kit = new module.SerialKit();
        return kit.available() ? kit : undefined;
      }, (): undefined => undefined);
    }
    return this.loading;
  }

  private async requireKit(): Promise<SerialKit> {
    const kit = await this.load();
    if (kit === undefined) {
      throw new BridgeError(BridgeStatus.Unsupported, 'Native serialManager is unavailable');
    }
    return kit;
  }
  supported(): boolean {
    return canIUse('SystemCapability.USB.USBManager.Serial');
  }

  async list(): Promise<SerialDeviceInfo[]> {
    const kit = await this.load();
    if (kit === undefined) return [];
    try {
      return kit.getPortList().map((port: Readonly<serialManager.SerialPort>): SerialDeviceInfo =>
        ({ id: port.portId.toString(), name: sanitizeDeviceText(port.deviceName) }));
    } catch (error) {
      const failure = mapKitError(error as Error);
      if (failure.status === BridgeStatus.Unsupported) return [];
      throw failure;
    }
  }

  async access(id: string, interactive: boolean): Promise<void> {
    const kit = await this.requireKit();
    const port = this.portId(id);
    try {
      if (kit.hasSerialRight(port) || (interactive && await kit.requestSerialRight(port))) return;
      throw new BridgeError(BridgeStatus.Permission, 'Serial port authorization is required');
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  async open(id: string, baud: number, dataBits: number, parity: number, stopBits: number,
    flow: number): Promise<SerialSession> {
    const kit = await this.requireKit();
    const port = this.portId(id);
    if (flow !== 0) throw new BridgeError(BridgeStatus.Unsupported, 'HarmonyOS native serial does not configure flow control');
    if (baud <= 0 || dataBits < 5 || dataBits > 8 || parity < 0 || parity > 2 || (stopBits !== 1 && stopBits !== 2)) {
      throw new BridgeError(BridgeStatus.InvalidArgument, 'Invalid serial port attributes');
    }
    try {
      kit.open(port);
      try {
        kit.setAttribute(port, baud, dataBits, parity, stopBits);
      } catch (error) {
        closeQuietly(() => kit.close(port));
        throw error as Error;
      }
    } catch (error) {
      throw mapKitError(error as Error);
    }
    return new SerialSession(kit, port);
  }

  private portId(id: string): number {
    const port = Number(id);
    if (!Number.isInteger(port) || port < 0 || port > 0x7fffffff || port.toString() !== id) {
      throw new BridgeError(BridgeStatus.NotFound, 'Unknown native serial port ID');
    }
    return port;
  }
}

export class SerialSession {
  private readonly kit: SerialKit;
  private readonly port: number;
  private readonly reads: SerialQueue = new SerialQueue();
  private readonly writes: SerialQueue = new SerialQueue();
  private closed: boolean = false;

  constructor(kit: SerialKit, port: number) {
    this.kit = kit;
    this.port = port;
  }

  async read(limit: number, timeoutMs: number): Promise<Uint8Array> {
    const buffer = new Uint8Array(limit);
    const count = await this.reads.submit(() => this.transfer(
      () => this.kit.read(this.port, buffer, this.timeout(timeoutMs)), buffer.length));
    return buffer.slice(0, count);
  }

  write(data: Uint8Array, timeoutMs: number): Promise<number> {
    const buffer = data.slice();
    return this.writes.submit(() => this.transfer(
      () => this.kit.write(this.port, buffer, this.timeout(timeoutMs)), buffer.length));
  }

  control(): never {
    if (this.closed) throw new BridgeError(BridgeStatus.Disconnected, 'Serial port is closed');
    throw new BridgeError(BridgeStatus.Unsupported, 'HarmonyOS native serial does not expose modem controls');
  }

  cancel(): void {
    this.reads.cancel();
    this.writes.cancel();
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    const failure = new BridgeError(BridgeStatus.Disconnected, 'Serial port is closed');
    this.reads.close(failure);
    this.writes.close(failure);
    closeQuietly(() => this.kit.close(this.port));
  }

  private timeout(timeoutMs: number): number {
    return Math.max(1, Math.min(timeoutMs, 0x7fffffff));
  }

  private async transfer(task: () => Promise<number>, capacity: number): Promise<number> {
    try {
      return transferLength(await task(), capacity);
    } catch (error) {
      const failure = mapKitError(error as Error);
      if (failure.platformCode === 31400003 || failure.platformCode === 31400005) {
        this.close();
        throw new BridgeError(BridgeStatus.Disconnected, failure.message, failure.platformCode);
      }
      throw failure;
    }
  }
}
