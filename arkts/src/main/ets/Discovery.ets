import { ALLBlueDevice, DeviceRecord } from './Device';
import { abortable } from './Cancellation';
import { mapEvents, native, nativeCall, nativeStream } from './Native';
import { DeviceOptions, SignalOptions } from './Options';
import { EventSink, EventStream, Stop, StreamListener, StreamSubscription } from './Stream';
import { Transport, transportCode } from './Wire';

export function devices(options?: DeviceOptions): Promise<ALLBlueDevice[]> {
  const selector = transportCode(options?.transport ?? Transport.All);
  return abortable(options?.signal, async (): Promise<ALLBlueDevice[]> => {
    const list = await nativeCall(() => native().devices(selector));
    return list.map((record: DeviceRecord): ALLBlueDevice => new ALLBlueDevice(record))
      .filter((device: ALLBlueDevice): boolean => options?.filter?.(device) ?? true);
  });
}

export function discover(options?: DeviceOptions): EventStream<ALLBlueDevice> {
  const selection = options?.transport ?? (options?.net === undefined ? Transport.All : Transport.Net);
  const selector = transportCode(selection !== Transport.Net && options?.classic !== undefined ? Transport.Classic : selection);
  const config: DeviceOptions = options ?? {};
  return nativeStream<ALLBlueDevice>((sink: EventSink<ALLBlueDevice>): Stop =>
    native().discover(selector, config, mapEvents<ALLBlueDevice, DeviceRecord>(sink, (record: DeviceRecord) => {
      const device = new ALLBlueDevice(record);
      return (options?.filter?.(device) ?? true) ? device : undefined;
    })), options?.signal, options?.queueCapacity);
}

export class DiscoveryWatcher {
  readonly stream: EventStream<ALLBlueDevice>;
  constructor(options?: DeviceOptions) { this.stream = discover(options); }
  listen(listener: StreamListener<ALLBlueDevice>): StreamSubscription { return this.stream.listen(listener); }
  close(): Promise<void> { return this.stream.cancel(); }
}

export function isDiscovering(transport: Transport = Transport.All): Promise<boolean> {
  return nativeCall(() => native().isDiscovering(transportCode(transport)));
}

export function watchDiscoveryState(transport: Transport = Transport.All, options?: SignalOptions): EventStream<boolean> {
  return nativeStream<boolean>((sink: EventSink<boolean>): Stop => native().watchDiscoveryState(transportCode(transport), sink),
    options?.signal);
}
