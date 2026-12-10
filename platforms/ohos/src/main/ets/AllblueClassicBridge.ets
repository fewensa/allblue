import type { BusinessError } from '@kit.BasicServicesKit';
import { access, connection, socket } from '@kit.ConnectivityKit';
import { BridgeError, BridgeStatus, DisconnectKind, closeQuietly, deadline, mapKitError } from './BridgeStatus';
import { sanitizeDeviceText } from './DeviceText';
import { EventQueue } from './EventQueue';
import type { ScanSession } from './EventQueue';
import { SerialQueue } from './SerialQueue';
import type { DeviceEvents } from './DeviceEvents';

export interface ClassicDevice {
  id: string;
  name?: string;
  paired?: boolean;
}

export class AllblueClassicBridge {
  private scans: Set<EventQueue<ClassicDevice>> = new Set<EventQueue<ClassicDevice>>();
  private scanTimer?: number;
  private onFound = (ids: string[]): void => {
    for (const id of ids) {
      const device = this.describe(id);
      this.scans.forEach((queue: EventQueue<ClassicDevice>) => queue.push(device));
    }
  };

  supported(): boolean {
    return typeof socket?.sppConnect === 'function';
  }

  private describe(id: string, paired?: boolean): ClassicDevice {
    let name: string | undefined;
    try {
      name = sanitizeDeviceText(connection.getRemoteDeviceName(id));
    } catch (_error) {
      // A device can disappear before its name is cached.
    }
    return { id: id, name: name, paired: paired };
  }

  list(): ClassicDevice[] {
    try {
      return connection.getPairedDevices().map((id: string) => this.describe(id, true));
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  scan(): ScanSession<ClassicDevice> {
    const events = new EventQueue<ClassicDevice>();
    if (this.scans.size === 0) {
      try {
        connection.on('bluetoothDeviceFind', this.onFound);
        connection.startBluetoothDiscovery();
        if (typeof connection.isBluetoothDiscovering === 'function') {
          this.scanTimer = setInterval(() => this.checkDiscovery(), 150);
        }
      } catch (error) {
        closeQuietly(() => connection.off('bluetoothDeviceFind', this.onFound));
        throw mapKitError(error as Error);
      }
    }
    this.scans.add(events);
    const session: ScanSession<ClassicDevice> = {
      events: events,
      close: () => {
        if (!this.scans.delete(events)) return;
        events.close(new BridgeError(BridgeStatus.Disconnected, 'Classic discovery stopped'));
        if (this.scans.size === 0) this.stopDiscovery(true);
      }
    };
    return session;
  }

  private checkDiscovery(): void {
    try {
      if (connection.isBluetoothDiscovering()) return;
      this.scans.forEach((queue: EventQueue<ClassicDevice>) => queue.finish());
      this.scans.clear();
      this.stopDiscovery(false);
    } catch (error) {
      this.scans.forEach((queue: EventQueue<ClassicDevice>) => queue.close(mapKitError(error as Error)));
      this.scans.clear();
      this.stopDiscovery(true);
    }
  }

  private stopDiscovery(stop: boolean): void {
    if (this.scanTimer !== undefined) clearInterval(this.scanTimer);
    this.scanTimer = undefined;
    if (stop) closeQuietly(() => connection.stopBluetoothDiscovery());
    closeQuietly(() => connection.off('bluetoothDeviceFind', this.onFound));
  }

  async pair(id: string, timeoutMs: number): Promise<void> {
    const updates = new EventQueue<number>(2);
    const onBond = (change: connection.BondStateParam): void => {
      if (change.deviceId === id) updates.push(change.state);
    };
    const expires = Date.now() + timeoutMs;
    try {
      if (connection.getPairState(id) === connection.BondState.BOND_STATE_BONDED) return;
      connection.on('bondStateChange', onBond);
      await deadline(connection.pairDevice(id), timeoutMs, 'Bluetooth pairing timed out');
      if (connection.getPairState(id) === connection.BondState.BOND_STATE_BONDED) return;
      for (;;) {
        const state = await updates.next(Math.max(0, expires - Date.now()));
        if (state === connection.BondState.BOND_STATE_BONDED) return;
        if (state === connection.BondState.BOND_STATE_INVALID) {
          throw new BridgeError(BridgeStatus.Permission, 'Bluetooth pairing was denied or failed');
        }
      }
    } catch (error) {
      throw mapKitError(error as Error);
    } finally {
      closeQuietly(() => connection.off('bondStateChange', onBond));
    }
  }

  async connect(id: string, uuid: string, channel: number, secure: boolean, timeoutMs: number,
    events?: DeviceEvents): Promise<ClassicSession> {
    if (channel !== 0) {
      throw new BridgeError(BridgeStatus.Unsupported, 'HarmonyOS SPP connects by service UUID');
    }
    const options: socket.SppOptions = { uuid: uuid, secure: secure, type: socket.SppType.SPP_RFCOMM };
    return new Promise<ClassicSession>((resolve, reject) => {
      let expired = false;
      const timer = setTimeout(() => {
        expired = true;
        reject(new BridgeError(BridgeStatus.Timeout, 'RFCOMM connection timed out'));
      }, timeoutMs);
      try {
        socket.sppConnect(id, options, (error: BusinessError, client: number) => {
          clearTimeout(timer);
          if (error?.code) {
            reject(mapKitError(error));
          } else if (expired) {
            closeQuietly(() => socket.sppCloseClientSocket(client));
          } else {
            const session = new ClassicSession(client, events);
            try {
              session.start();
              resolve(session);
            } catch (startError) {
              session.close();
              reject(mapKitError(startError as Error));
            }
          }
        });
      } catch (error) {
        clearTimeout(timer);
        reject(mapKitError(error as Error));
      }
    });
  }
}

export class ClassicSession {
  private readonly client: number;
  private readonly events?: DeviceEvents;
  private readonly incoming: EventQueue<Uint8Array> = new EventQueue<Uint8Array>();
  private readonly writes: SerialQueue = new SerialQueue();
  private remainder: Uint8Array = new Uint8Array(0);
  private reading: boolean = false;
  private closed: boolean = false;
  private listening: boolean = false;

  constructor(client: number, events?: DeviceEvents) {
    this.client = client;
    this.events = events;
  }

  private onData = (buffer: ArrayBuffer): void => {
    if (this.closed) return;
    if (buffer.byteLength === 0) {
      this.finish(DisconnectKind.PeerClosed, 'RFCOMM peer closed the stream');
    } else {
      const data = new Uint8Array(buffer.slice(0));
      this.incoming.push(data);
      this.events?.onData(data);
    }
  };

  private onAdapter = (state: access.BluetoothState): void => {
    if (state === access.BluetoothState.STATE_OFF || state === access.BluetoothState.STATE_TURNING_OFF) {
      this.finish(DisconnectKind.BluetoothLinkLost, 'Bluetooth adapter turned off');
    }
  };

  start(): void {
    access.on('stateChange', this.onAdapter);
    if (typeof socket.sppReadAsync === 'function') this.pump();
    else this.listen();
  }

  private listen(): void {
    socket.on('sppRead', this.client, this.onData);
    this.listening = true;
  }

  private async pump(): Promise<void> {
    try {
      while (!this.closed) this.onData(await socket.sppReadAsync(this.client));
    } catch (error) {
      const failure = mapKitError(error as Error);
      if (this.closed) return;
      if (failure.status === BridgeStatus.Unsupported) {
        try {
          this.listen();
          return;
        } catch (listenError) {
          this.finish(DisconnectKind.TransportError, mapKitError(listenError as Error).message);
          return;
        }
      }
      this.finish(DisconnectKind.BluetoothLinkLost, failure.message);
    }
  }

  async read(limit: number, timeoutMs: number): Promise<Uint8Array> {
    if (this.closed) throw new BridgeError(BridgeStatus.Disconnected, 'RFCOMM connection is closed');
    if (this.reading) throw new BridgeError(BridgeStatus.Busy, 'RFCOMM read already pending');
    if (limit === 0) return new Uint8Array(0);
    this.reading = true;
    try {
      const data = this.remainder.length > 0 ? this.remainder : await this.incoming.next(timeoutMs);
      if (this.closed) throw new BridgeError(BridgeStatus.Disconnected, 'RFCOMM connection is closed');
      this.remainder = data.subarray(limit);
      return data.slice(0, limit);
    } finally {
      this.reading = false;
    }
  }

  write(data: Uint8Array, timeoutMs: number): Promise<number> {
    const buffer = data.slice().buffer;
    return this.writes.submit(async (): Promise<number> => {
      if (typeof socket.sppWriteAsync === 'function') {
        try {
          await deadline(socket.sppWriteAsync(this.client, buffer), timeoutMs, 'RFCOMM write timed out');
          return data.length;
        } catch (error) {
          const failure = mapKitError(error as Error);
          if (failure.status !== BridgeStatus.Unsupported) {
            if (failure.status === BridgeStatus.Disconnected || failure.status === BridgeStatus.Timeout) {
              this.finish(DisconnectKind.BluetoothLinkLost, failure.message, failure);
            }
            throw failure;
          }
        }
      }
      try {
        socket.sppWrite(this.client, buffer);
        return data.length;
      } catch (error) {
        const failure = mapKitError(error as Error);
        if (failure.status === BridgeStatus.Disconnected) {
          this.finish(DisconnectKind.BluetoothLinkLost, failure.message, failure);
        }
        throw failure;
      }
    });
  }

  cancel(): void {
    this.incoming.cancel();
    this.writes.cancel();
  }

  close(): void {
    this.finish(DisconnectKind.LocalClose, 'RFCOMM connection closed');
  }

  private finish(kind: DisconnectKind, message: string, failure?: BridgeError): void {
    if (this.closed) return;
    this.closed = true;
    const terminal = failure ?? new BridgeError(BridgeStatus.Disconnected, message);
    this.incoming.close(terminal);
    this.writes.close(terminal);
    this.remainder = new Uint8Array(0);
    if (this.listening) closeQuietly(() => socket.off('sppRead', this.client, this.onData));
    closeQuietly(() => access.off('stateChange', this.onAdapter));
    closeQuietly(() => socket.sppCloseClientSocket(this.client));
    this.events?.onDisconnect(kind, terminal.status, message);
  }
}
