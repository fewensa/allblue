import { AccessRequest, AccessResult } from './AccessTypes';
import { abortable } from './Cancellation';
import { ALLBlueChannel, BleChannel } from './Channel';
import { ALLBlueDevice, AccessoryEvent } from './Device';
import { DiscoveryWatcher, devices, discover, isDiscovering, watchDiscoveryState } from './Discovery';
import { InternalError, InvalidArgumentError, UnsupportedError } from './Errors';
import { NativeAccessoryEvent, mapEvents, native, nativeCall, nativeStream, nativeSync } from './Native';
import { NetAccess } from './Network';
import { controlledOpen } from './Open';
import { AccessOptions, BleEndpoint, ClassicEndpoint, DeviceOptions, Endpoint, NetEndpoint,
  OpenOptions, ReadOptions, SerialEndpoint, SignalOptions, UsbEndpoint } from './Options';
import { EventSink, EventStream, Stop } from './Stream';
import { AccessStatus, BleAdapterState, ConcreteTransport, Transport, accessStatusFromCode, transportsFromMask } from './Wire';

export class BleAccess {
  adapterState(): Promise<BleAdapterState> { return nativeCall(() => native().bleAdapterState()); }
  watchAdapterState(options?: SignalOptions): EventStream<BleAdapterState> {
    return nativeStream<BleAdapterState>((sink: EventSink<BleAdapterState>): Stop => native().watchBleAdapterState(sink),
      options?.signal);
  }
}

export class ClassicAccessories {
  showAccessoryPicker(options?: ReadOptions): Promise<void> {
    return abortable(options?.signal, () => nativeCall(() => native().showAccessoryPicker(options?.timeoutMs)));
  }
  watchAccessories(options?: SignalOptions): EventStream<AccessoryEvent> {
    return nativeStream<AccessoryEvent>((sink: EventSink<AccessoryEvent>): Stop => native().watchAccessories(
      mapEvents<AccessoryEvent, NativeAccessoryEvent>(sink, (raw: NativeAccessoryEvent): AccessoryEvent => {
        return { attached: raw.attached, device: new ALLBlueDevice(raw.device) };
      })), options?.signal);
  }
}

export class ALLBlue {
  static readonly ble: BleAccess = new BleAccess();
  static readonly classic: ClassicAccessories = new ClassicAccessories();
  static readonly net: NetAccess = new NetAccess();

  static devices(options?: DeviceOptions): Promise<ALLBlueDevice[]> { return devices(options); }
  static discover(options?: DeviceOptions): EventStream<ALLBlueDevice> { return discover(options); }
  static watch(options?: DeviceOptions): DiscoveryWatcher { return new DiscoveryWatcher(options); }
  static isDiscovering(transport: Transport = Transport.All): Promise<boolean> { return isDiscovering(transport); }
  static watchDiscoveryState(transport: Transport = Transport.All, options?: SignalOptions): EventStream<boolean> {
    return watchDiscoveryState(transport, options);
  }
  static supportedTransports(): Set<ConcreteTransport> { return supportedTransports(); }
  static supportsTransport(transport: Transport): boolean { return supportsTransport(transport); }

  static async open(endpoint: Endpoint, options?: OpenOptions): Promise<ALLBlueChannel> {
    if (endpoint.transport === Transport.Ble) return ALLBlue.openBle(endpoint as BleEndpoint, options);
    if (endpoint.transport === Transport.All) throw new InvalidArgumentError('Open requires a concrete transport');
    const channel = await controlledOpen(options, job => native().open(endpoint, job));
    return new ALLBlueChannel(channel);
  }
  static async openBle(endpoint: BleEndpoint, options?: OpenOptions): Promise<BleChannel> {
    requireTransport(endpoint, Transport.Ble);
    const channel = await controlledOpen(options, job => native().openBle(endpoint, job));
    return new BleChannel(channel);
  }
  static async openClassic(endpoint: ClassicEndpoint, options?: OpenOptions): Promise<ALLBlueChannel> {
    requireTransport(endpoint, Transport.Classic);
    return ALLBlue.open(endpoint, options);
  }
  static async openUsb(endpoint: UsbEndpoint, options?: OpenOptions): Promise<ALLBlueChannel> {
    requireTransport(endpoint, Transport.Usb);
    return ALLBlue.open(endpoint, options);
  }
  static async openSerial(endpoint: SerialEndpoint, options?: OpenOptions): Promise<ALLBlueChannel> {
    requireTransport(endpoint, Transport.Serial);
    return ALLBlue.open(endpoint, options);
  }
  static async openNet(endpoint: NetEndpoint, options?: OpenOptions): Promise<ALLBlueChannel> {
    requireTransport(endpoint, Transport.Net);
    return ALLBlue.open(endpoint, options);
  }

  static access(request: AccessRequest, options?: AccessOptions): Promise<AccessResult> {
    return abortable(options?.signal, async (): Promise<AccessResult> => {
      try {
        const raw = await nativeCall(() => native().access(request, options?.interactive ?? false, options?.signal));
        const status = accessStatusFromCode(raw.status);
        if (status === AccessStatus.Ready) {
          if (request.endpoint !== undefined && raw.endpoint === undefined) {
            throw new InternalError('Missing prepared access endpoint');
          }
          return { status: status, endpoint: raw.endpoint };
        }
        return { status: status, message: raw.message };
      } catch (error) {
        if (error instanceof UnsupportedError) return { status: AccessStatus.Unsupported, message: error.message };
        throw error;
      }
    });
  }
  static accessStatus(request: AccessRequest, options?: SignalOptions): Promise<AccessResult> {
    const config: AccessOptions = { signal: options?.signal, interactive: false };
    return ALLBlue.access(request, config);
  }
  static requestAccess(request: AccessRequest, options?: SignalOptions): Promise<AccessResult> {
    const config: AccessOptions = { signal: options?.signal, interactive: true };
    return ALLBlue.access(request, config);
  }
}

function requireTransport(endpoint: Endpoint, expected: Transport): void {
  if (endpoint.transport !== expected) throw new InvalidArgumentError('Expected endpoint transport ' + expected);
}

export function supportedTransports(): Set<ConcreteTransport> {
  return transportsFromMask(nativeSync(() => native().supportedTransports()));
}
export function supportsTransport(transport: Transport): boolean {
  const available = supportedTransports();
  return transport === Transport.All ? available.size > 0 : available.has(transport);
}
export async function openCustomLoopback(): Promise<ALLBlueChannel> {
  return new ALLBlueChannel(await nativeCall(() => native().openCustomLoopback()));
}
