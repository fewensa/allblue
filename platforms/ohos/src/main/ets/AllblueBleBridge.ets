import { access, ble } from '@kit.ConnectivityKit';
import { BridgeError, BridgeStatus, DisconnectKind, closeQuietly, deadline, mapKitError } from './BridgeStatus';
import { sanitizeDeviceText } from './DeviceText';
import { EventQueue } from './EventQueue';
import type { ScanSession } from './EventQueue';
import { SerialQueue } from './SerialQueue';
import type { DeviceEvents } from './DeviceEvents';
import { parseAdvertisement } from './BleAdvertisement';
import type { BleAdvertisement } from './BleAdvertisement';

interface ProfileCharacteristic {
  uuid: string;
  read?: boolean;
  write?: boolean;
  write_without_response?: boolean;
  notify?: boolean;
  indicate?: boolean;
}

interface ProfileService {
  uuid: string;
  characteristics: ProfileCharacteristic[];
}

export interface BleNotification {
  uuid: string;
  data: Uint8Array;
}

export class AllblueBleBridge {
  private cache: Map<string, BleAdvertisement> = new Map<string, BleAdvertisement>();
  private scans: Set<EventQueue<BleAdvertisement>> = new Set<EventQueue<BleAdvertisement>>();
  private onFound = (results: ble.ScanResult[]): void => {
    for (const result of results) {
      const item = parseAdvertisement(result.deviceId, result.rssi, new Uint8Array(result.data),
        sanitizeDeviceText(result.deviceName), result.connectable);
      if (this.cache.size >= 256 && !this.cache.has(item.id)) {
        const first = this.cache.keys().next();
        if (!first.done) this.cache.delete(first.value);
      }
      this.cache.set(item.id, item);
      this.scans.forEach((queue: EventQueue<BleAdvertisement>) => queue.push(item));
    }
  };

  supported(): boolean {
    return typeof ble?.createGattClientDevice === 'function';
  }

  state(): number {
    if (!this.supported()) return 1;
    try {
      return access.getState() === access.BluetoothState.STATE_ON ? 4 : 3;
    } catch (error) {
      const status = mapKitError(error as Error).status;
      if (status === BridgeStatus.Permission) return 2;
      if (status === BridgeStatus.Unsupported) return 1;
      return 0;
    }
  }

  list(): BleAdvertisement[] {
    return Array.from(this.cache.values());
  }

  scan(): ScanSession<BleAdvertisement> {
    const events = new EventQueue<BleAdvertisement>();
    if (this.scans.size === 0) {
      try {
        ble.on('BLEDeviceFind', this.onFound);
        ble.startBLEScan([]);
      } catch (error) {
        closeQuietly(() => ble.off('BLEDeviceFind', this.onFound));
        throw mapKitError(error as Error);
      }
    }
    this.scans.add(events);
    const session: ScanSession<BleAdvertisement> = {
      events: events,
      close: () => {
        if (!this.scans.delete(events)) return;
        events.close(new BridgeError(BridgeStatus.Disconnected, 'BLE scan stopped'));
        if (this.scans.size === 0) {
          closeQuietly(() => ble.stopBLEScan());
          closeQuietly(() => ble.off('BLEDeviceFind', this.onFound));
        }
      }
    };
    return session;
  }

  async connect(id: string, preferredMtu: number, timeoutMs: number, events?: DeviceEvents): Promise<BleSession> {
    let session: BleSession | undefined;
    try {
      session = new BleSession(ble.createGattClientDevice(id), events);
      await session.open(preferredMtu, timeoutMs);
      return session;
    } catch (error) {
      session?.close();
      throw mapKitError(error as Error);
    }
  }
}

export class BleSession {
  readonly notifications: EventQueue<BleNotification> = new EventQueue<BleNotification>();
  private readonly client: ble.GattClientDevice;
  private readonly events?: DeviceEvents;
  private readonly transfers: SerialQueue = new SerialQueue();
  private readonly connection: EventQueue<number> = new EventQueue<number>(1);
  private readonly mtuChanges: EventQueue<number> = new EventQueue<number>(1);
  private gatt: ble.GattService[] = [];
  private mtuValue: number = 23;
  private connected: boolean = false;
  private closed: boolean = false;

  constructor(client: ble.GattClientDevice, events?: DeviceEvents) {
    this.client = client;
    this.events = events;
  }

  private onState = (change: ble.BLEConnectionChangeState): void => {
    if (this.closed) return;
    if (change.state === 2) {
      this.connected = true;
      this.connection.push(change.state);
    } else if (change.state === 0) {
      this.finish(DisconnectKind.BluetoothLinkLost, change.reasonMessage ?? 'BLE connection lost');
    }
  };

  private onMtu = (mtu: number): void => {
    if (this.closed || !Number.isInteger(mtu) || mtu < 23 || mtu > 517) return;
    this.mtuValue = mtu;
    this.mtuChanges.push(mtu);
    this.events?.onMtu?.(mtu);
  };

  private onData = (value: ble.BLECharacteristic): void => {
    if (this.closed) return;
    const data = new Uint8Array(value.characteristicValue.slice(0));
    const item: BleNotification = { uuid: value.characteristicUuid, data: data };
    this.notifications.push(item);
    this.events?.onData(data, value.serviceUuid, value.characteristicUuid);
  };

  async open(preferredMtu: number, timeoutMs: number): Promise<void> {
    const expires = Date.now() + timeoutMs;
    this.client.on('BLEConnectionStateChange', this.onState);
    this.client.on('BLEMtuChange', this.onMtu);
    this.client.on('BLECharacteristicChange', this.onData);
    this.client.connect();
    await this.connection.next(timeoutMs);
    this.gatt = await deadline(this.client.getServices(), Math.max(0, expires - Date.now()), 'BLE service discovery timed out');
    this.ensureOpen();
    if (preferredMtu >= 23 && preferredMtu <= 517 && preferredMtu !== this.mtuValue) {
      try {
        this.client.setBLEMtuSize(preferredMtu);
        await this.mtuChanges.next(Math.min(1000, Math.max(0, expires - Date.now())));
      } catch (error) {
        const status = mapKitError(error as Error).status;
        if (status !== BridgeStatus.Timeout && status !== BridgeStatus.Unsupported) throw error;
      }
    }
    this.ensureOpen();
  }

  mtu(): number {
    this.ensureOpen();
    return this.mtuValue;
  }

  services(): ProfileService[] {
    this.ensureOpen();
    return this.gatt.map((service: ble.GattService): ProfileService => {
      const characteristics = service.characteristics.map((characteristic: ble.BLECharacteristic): ProfileCharacteristic => {
        const properties = characteristic.properties;
        return {
          uuid: characteristic.characteristicUuid,
          read: properties?.read,
          write: properties?.write,
          write_without_response: properties?.writeNoResponse,
          notify: properties?.notify,
          indicate: properties?.indicate
        };
      });
      return { uuid: service.serviceUuid, characteristics: characteristics };
    });
  }

  async write(uuid: string, data: Uint8Array, response: boolean, timeoutMs: number, service: string = ''): Promise<number> {
    const source = this.characteristic(uuid, service);
    const value: ble.BLECharacteristic = {
      serviceUuid: source.serviceUuid,
      characteristicUuid: source.characteristicUuid,
      characteristicValue: data.slice().buffer,
      descriptors: source.descriptors
    };
    return this.transfers.submit(async (): Promise<number> => {
      this.ensureOpen();
      await this.runTransfer(this.client.writeCharacteristicValue(value,
        response ? ble.GattWriteType.WRITE : ble.GattWriteType.WRITE_NO_RESPONSE), timeoutMs);
      return data.length;
    });
  }

  async subscribe(uuid: string, timeoutMs: number, service: string = ''): Promise<void> {
    const value = this.characteristic(uuid, service);
    await this.transfers.submit(async (): Promise<number> => {
      this.ensureOpen();
      const task = value.properties?.indicate && !value.properties?.notify
        ? this.client.setCharacteristicChangeIndication(value, true)
        : this.client.setCharacteristicChangeNotification(value, true);
      await this.runTransfer(task, timeoutMs);
      return 0;
    });
  }

  async read(uuid: string, limit: number, timeoutMs: number, service: string = ''): Promise<Uint8Array> {
    const value = this.characteristic(uuid, service);
    let data = new Uint8Array(0);
    await this.transfers.submit(async (): Promise<number> => {
      this.ensureOpen();
      const result = await this.runTransfer(this.client.readCharacteristicValue(value), timeoutMs);
      data = new Uint8Array(result.characteristicValue.slice(0, limit));
      return data.length;
    });
    return data;
  }

  rssi(timeoutMs: number): Promise<number> {
    this.ensureOpen();
    return deadline(this.client.getRssiValue(), timeoutMs, 'BLE RSSI request timed out');
  }

  cancel(): void {
    this.notifications.cancel();
    this.transfers.cancel();
  }

  close(): void {
    this.finish(DisconnectKind.LocalClose, 'BLE connection closed');
  }

  private async runTransfer<T>(task: Promise<T>, timeoutMs: number): Promise<T> {
    try {
      return await deadline(task, timeoutMs, 'BLE GATT operation timed out');
    } catch (error) {
      const failure = mapKitError(error as Error);
      // The kit has no per-operation cancellation. Retire a timed-out GATT
      // client before another operation can overlap it.
      if (failure.status === BridgeStatus.Timeout) {
        this.finish(DisconnectKind.TransportError, failure.message, failure);
      } else if (failure.status === BridgeStatus.Disconnected) {
        this.finish(DisconnectKind.BluetoothLinkLost, failure.message, failure);
      }
      throw failure;
    }
  }

  private ensureOpen(): void {
    if (!this.connected || this.closed) throw new BridgeError(BridgeStatus.Disconnected, 'BLE connection is closed');
  }

  private characteristic(uuid: string, serviceUuid: string): ble.BLECharacteristic {
    this.ensureOpen();
    let match: ble.BLECharacteristic | undefined;
    for (const service of this.gatt) {
      if (serviceUuid.length > 0 && service.serviceUuid.toLowerCase() !== serviceUuid.toLowerCase()) continue;
      for (const value of service.characteristics) {
        if (value.characteristicUuid.toLowerCase() !== uuid.toLowerCase()) continue;
        if (match !== undefined) throw new BridgeError(BridgeStatus.InvalidArgument, 'Ambiguous BLE characteristic UUID');
        match = value;
      }
    }
    if (match === undefined) throw new BridgeError(BridgeStatus.NotFound, 'BLE characteristic not found');
    return match;
  }

  private finish(kind: DisconnectKind, message: string, failure?: BridgeError): void {
    if (this.closed) return;
    this.closed = true;
    const error = failure ?? new BridgeError(BridgeStatus.Disconnected, message);
    this.connection.close(error);
    this.mtuChanges.close(error);
    this.notifications.close(error);
    this.transfers.close(error);
    closeQuietly(() => this.client.off('BLEConnectionStateChange', this.onState));
    closeQuietly(() => this.client.off('BLEMtuChange', this.onMtu));
    closeQuietly(() => this.client.off('BLECharacteristicChange', this.onData));
    closeQuietly(() => this.client.disconnect());
    closeQuietly(() => this.client.close());
    this.events?.onDisconnect(kind, error.status, message);
  }
}
